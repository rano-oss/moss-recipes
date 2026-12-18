// SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! BMKT request/response helpers over a [`UsbTransport`].

use fprint_core::{EnrollProgress, Error, FingerStatus, Result, RetryReason};

use crate::moc::synaptics::ids::SynapticsIds;
use crate::moc::synaptics::payload::{bmkt_delete_payload, bmkt_enroll_payload};
use crate::moc::synaptics::proto::{
    check_firmware, decode_verify_progress, BmktOp, BmktRequest, BmktResponse, ENROLL_STAGES,
    EVT_FINGER_REPORT, RAW_GET_VERSION, RAW_POLL_EVENT, RSP_CAPTURE_COMPLETE, RSP_DELETE_OK,
    RSP_ENROLL_OK, RSP_ENROLL_PROGRESS, RSP_ENROLL_READY, RSP_VERIFY_READY,
    USB_ASYNC_MESSAGE_PENDING, VERSION_LEN,
};
use crate::usb::UsbTransport;

/// Next read size for framed BMKT replies (bulk max packet is enough for short acks;
/// longer replies still fit in a few packets — we ask for a generous upper bound).
const RESP_READ_MAX: usize = 266;

/// How long we wait for BMKT firmware to finish post-S3 / post-reset boot.
///
/// After wake the sensor often answers `RAW_GET_VERSION` with major < 10 (e.g. 8.x) or a
/// cancelled short read. Waiting here avoids sysfs `authorized` thrash that hard-wedges the
/// reader.
const BRING_UP_BUDGET: std::time::Duration = std::time::Duration::from_millis(2500);

/// Pause between bring-up attempts while firmware is still booting.
const BRING_UP_STEP: std::time::Duration = std::time::Duration::from_millis(80);

/// Run the observed bring-up: raw version query, then two [`BmktOp::SensorInit`] commands.
///
/// Matches the capture preamble after SET_CONFIGURATION. Retries for up to [`BRING_UP_BUDGET`]
/// when the version read looks like a still-booting sensor (cancelled / short blob / firmware
/// below the accepted major) so Claim does not escalate to USB reset for a transient race.
///
/// # Errors
/// Transport failures, bad framing, or firmware still below the accepted major after the budget.
pub async fn bring_up<T: UsbTransport>(transport: &mut T, seq: &mut u8) -> Result<(u8, u8)> {
    let start = std::time::Instant::now();
    loop {
        *seq = 1;
        match bring_up_once(transport, seq).await {
            Ok(fw) => return Ok(fw),
            Err(e) if bring_up_booting(&e) => {
                if start.elapsed() >= BRING_UP_BUDGET {
                    return Err(e);
                }
                eprintln!("bring_up: transient ({e}) — retry");
                std::thread::sleep(BRING_UP_STEP);
            }
            Err(e) => return Err(e),
        }
    }
}

/// True when the error looks like firmware still coming up after sleep/USB reset.
fn bring_up_booting(err: &Error) -> bool {
    match err {
        Error::Transport(msg) => {
            msg.contains("transfer was cancelled")
                || msg.contains("version blob")
                || msg.contains("below minimum")
        }
        _ => false,
    }
}

async fn bring_up_once<T: UsbTransport>(transport: &mut T, seq: &mut u8) -> Result<(u8, u8)> {
    transport
        .bulk_out(SynapticsIds::EP_BULK_OUT, &[RAW_GET_VERSION])
        .await?;
    let version = transport
        .bulk_in(SynapticsIds::EP_BULK_IN, VERSION_LEN)
        .await?;
    let fw = check_firmware(&version)?;

    // Capture always issues SensorInit at seq=1 then again at seq=2 before ops.
    let _ = framed_cmd(transport, seq, BmktOp::SensorInit, &[]).await?;
    let _ = framed_cmd(transport, seq, BmktOp::SensorInit, &[]).await?;
    Ok(fw)
}

/// Send one framed command and read/parse the matching response.
///
/// # Errors
/// Transport or decode failures; also if the response sequence number mismatches.
pub async fn framed_cmd<T: UsbTransport>(
    transport: &mut T,
    seq: &mut u8,
    op: BmktOp,
    payload: &[u8],
) -> Result<BmktResponse> {
    let this = *seq;
    *seq = (*seq).wrapping_add(1);
    let req = BmktRequest::for_op(this, op, payload.to_vec());
    transport
        .bulk_out(SynapticsIds::EP_BULK_OUT, &req.encode()?)
        .await?;
    let raw = transport
        .bulk_in(SynapticsIds::EP_BULK_IN, RESP_READ_MAX)
        .await?;
    let resp = BmktResponse::decode(&raw)?;
    if resp.seq != this {
        return Err(fprint_core::Error::Transport(format!(
            "BMKT seq mismatch: sent {this}, got {}",
            resp.seq
        )));
    }
    Ok(resp)
}

/// Cancel any in-flight wait (observed before session teardown).
///
/// # Errors
/// Transport or decode failures.
pub async fn cancel<T: UsbTransport>(transport: &mut T, seq: &mut u8) -> Result<BmktResponse> {
    framed_cmd(transport, seq, BmktOp::Cancel, &[]).await
}

/// Capture teardown after list/verify: [`BmktOp::Cancel`] then [`BmktOp::SessionFin`].
///
/// Without `SessionFin`, the sensor can accept one or two more verifies and then wedge
/// the next `SensorInit` (Claim/Open hangs on bulk-IN until USB timeout).
///
/// # Errors
/// Transport or decode failures from either command.
pub async fn end_session<T: UsbTransport>(transport: &mut T, seq: &mut u8) -> Result<()> {
    let _ = cancel(transport, seq).await?;
    let _ = framed_cmd(transport, seq, BmktOp::SessionFin, &[]).await?;
    Ok(())
}

/// How long we wait for VERIFY_OK / no-match after starting verify.
const VERIFY_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// After a *no-match*, wait this long for finger-off before returning to the client.
///
/// Greeter restarts `VerifyStart` immediately on `verify-no-match`. If the finger is still
/// down, the next `VERIFY_USER` returns `0x67` with no new scan and burns the client's
/// retry budget in milliseconds. Matches must return immediately so unlock is not gated
/// on lifting the finger.
const FINGER_GONE_WAIT: std::time::Duration = std::time::Duration::from_secs(8);

/// How many times we clear + retry when VERIFY returns [`Error::Busy`] / stimulus.
const VERIFY_BUSY_RETRIES: u32 = 5;

/// Pause after Cancel when the sensor reported `BMKT_FP_SYSTEM_BUSY` (102).
const BUSY_CLEAR_WAIT: std::time::Duration = std::time::Duration::from_millis(200);

/// Drive one verify pass against a stored user-id and return whether it matched.
///
/// Flow (interop with libfprint synaptics `VERIFY_USER`):
/// 1) `VerifyUser` (`0x65`) with userid bytes
/// 2) wait on interrupt → `0xa8` poll → BMKT reply until `0x68` / no-match `0x67`
/// 3) `Cancel`; on no-match, wait for finger-off before returning
///
/// `verify_payload` must be the bare userid bytes from FP3 `(y@ay)` (not a GVariant wrapper).
///
/// # Errors
/// Transport/protocol failures, or VERIFY_FAIL with a non-no-match result.
pub async fn verify_once_with_status<T, F>(
    transport: &mut T,
    seq: &mut u8,
    verify_payload: &[u8],
    mut on_status: F,
) -> Result<bool>
where
    T: UsbTransport,
    F: FnMut(FingerStatus),
{
    // Drop any leftover in-flight op so the first VERIFY is not answered with busy/102.
    let _ = cancel(transport, seq).await;

    let mut attempt = 0u32;
    let (matched, saw_ready) = loop {
        match verify_userid_until_result(transport, seq, verify_payload, &mut on_status).await {
            // Real scan armed (READY seen): accept match / no-match.
            Ok(pair @ (_, true)) => break pair,
            // Immediate 0x67 with no READY — common after wake/Open while the MoC is still
            // settling, and also for a userid missing on-sensor. Soft-clear a few times so the
            // greeter does not flash "did not match — try again" before any touch. After the
            // budget, surface Busy so the daemon re-arms quietly (never a terminal no-match).
            Ok((false, false)) if attempt < VERIFY_BUSY_RETRIES => {
                attempt += 1;
                eprintln!(
                    "verify: immediate no-match without READY — Cancel + retry {attempt}/{VERIFY_BUSY_RETRIES}"
                );
                let _ = cancel(transport, seq).await;
                on_status(FingerStatus::NONE);
                std::thread::sleep(BUSY_CLEAR_WAIT);
            }
            Ok((false, false)) => {
                let _ = cancel(transport, seq).await;
                on_status(FingerStatus::NONE);
                return Err(Error::Busy);
            }
            Ok(pair) => break pair,
            Err(Error::Busy) if attempt < VERIFY_BUSY_RETRIES => {
                attempt += 1;
                eprintln!("verify: sensor busy (102) — Cancel + retry {attempt}/{VERIFY_BUSY_RETRIES}");
                let _ = cancel(transport, seq).await;
                // No async timer in this crate (deliberately runtime-free); USB path already blocks.
                std::thread::sleep(BUSY_CLEAR_WAIT);
            }
            Err(Error::Busy) => {
                let _ = cancel(transport, seq).await;
                on_status(FingerStatus::NONE);
                return Err(Error::Busy);
            }
            // Stimulus 213 (finger/palm reported on sensor) — often a false wake/lock glitch.
            // Clear + retry silently; after the budget return Busy so the daemon does not emit
            // "remove your finger" when the user never touched the reader.
            Err(Error::RetryScan(RetryReason::RemoveAndRetry))
                if attempt < VERIFY_BUSY_RETRIES =>
            {
                attempt += 1;
                eprintln!(
                    "verify: stimulus (213) — Cancel + wait finger-gone + retry {attempt}/{VERIFY_BUSY_RETRIES}"
                );
                let _ = cancel(transport, seq).await;
                on_status(FingerStatus::NONE);
                let _ = wait_finger_gone(transport, &mut on_status).await;
            }
            Err(Error::RetryScan(RetryReason::RemoveAndRetry)) => {
                let _ = cancel(transport, seq).await;
                on_status(FingerStatus::NONE);
                return Err(Error::Busy);
            }
            Err(e) => return Err(e),
        }
    };
    settle_after_result(transport, seq, matched, saw_ready, &mut on_status).await;
    Ok(matched)
}

/// Identify for greeter `"any"`: sequential [`verify_once_with_status`] per gallery userid.
///
/// The list-verify `0xe1`/`0xe3` seed path returns `0x63` on this unit in live dogfood and
/// leaves VERIFY_USER returning immediate no-match — so we do not use it until a full
/// successful identify capture exists. Each VERIFY_USER Cancel + finger-gone waits so the
/// greeter does not burn retries in one millisecond.
///
/// # Errors
/// Transport/protocol failures from the underlying verify wait.
pub async fn identify_userids_with_status<T, F>(
    transport: &mut T,
    seq: &mut u8,
    userids: &[Vec<u8>],
    mut on_status: F,
) -> Result<Option<usize>>
where
    T: UsbTransport,
    F: FnMut(FingerStatus),
{
    if userids.is_empty() {
        return Ok(None);
    }

    for (idx, userid) in userids.iter().enumerate() {
        eprintln!(
            "identify: VERIFY_USER gallery[{idx}] userid={}",
            String::from_utf8_lossy(userid)
        );
        let matched =
            verify_once_with_status(transport, seq, userid, &mut on_status).await?;
        if matched {
            return Ok(Some(idx));
        }
    }
    Ok(None)
}

/// `VerifyUser` + wait until match / no-match. Does **not** Cancel or wait finger-gone.
///
/// Returns `(matched, saw_ready)` — `saw_ready` is set once the sensor reached
/// [`RSP_VERIFY_READY`], meaning a real scan was armed (vs immediate `0x67` for a
/// missing userid / finger-still-down).
async fn verify_userid_until_result<T, F>(
    transport: &mut T,
    seq: &mut u8,
    verify_payload: &[u8],
    on_status: &mut F,
) -> Result<(bool, bool)>
where
    T: UsbTransport,
    F: FnMut(FingerStatus),
{
    eprintln!(
        "verify: VERIFY_USER userid={}",
        String::from_utf8_lossy(verify_payload)
    );
    let resp = framed_cmd(transport, seq, BmktOp::VerifyUser, verify_payload).await?;
    eprintln!(
        "verify: initial reply cmd={:#04x} payload={:02x?}",
        resp.cmd, resp.payload
    );
    let mut saw_ready = resp.cmd == RSP_VERIFY_READY;
    if let Some(done) = handle_verify_reply(&resp, on_status)? {
        if !done {
            eprintln!(
                "verify: immediate no-match (userid missing on sensor, or finger still down) payload={:02x?}",
                resp.payload
            );
        }
        return Ok((done, saw_ready));
    }

    let deadline = std::time::Instant::now() + VERIFY_WAIT;
    while std::time::Instant::now() < deadline {
        let irq = match transport
            .interrupt_in(
                SynapticsIds::EP_INTERRUPT_IN,
                SynapticsIds::INTERRUPT_MAX_PACKET,
            )
            .await
        {
            Ok(b) => b,
            Err(e) => {
                eprintln!("verify: interrupt_in failed after READY: {e}");
                return Err(e);
            }
        };
        if irq.first().copied().unwrap_or(0) & USB_ASYNC_MESSAGE_PENDING == 0 {
            continue;
        }
        eprintln!("verify: irq pending bytes={irq:02x?}");

        if let Err(e) = transport
            .bulk_out(SynapticsIds::EP_BULK_OUT, &[RAW_POLL_EVENT])
            .await
        {
            // Stale Cancel/VERIFY irq can assert PENDING then lose the race on bulk;
            // keep waiting for a real finger event instead of verify-disconnected.
            if transport_cancelled(&e) {
                eprintln!("verify: RAW_POLL bulk_out cancelled — ignore spurious irq");
                continue;
            }
            eprintln!("verify: RAW_POLL bulk_out failed: {e}");
            return Err(e);
        }
        let poll = match transport
            .bulk_in(SynapticsIds::EP_BULK_IN, RESP_READ_MAX)
            .await
        {
            Ok(b) => b,
            Err(e) if transport_cancelled(&e) => {
                // Exactly the boot/login failure mode: READY → ~800ms → verify-disconnected
                // with no finger, because a pending irq's 0xa8 poll timed out.
                eprintln!("verify: RAW_POLL bulk_in cancelled — ignore spurious irq");
                continue;
            }
            Err(e) => {
                eprintln!("verify: RAW_POLL bulk_in failed: {e}");
                return Err(e);
            }
        };
        let resp = BmktResponse::decode(&poll)?;
        if resp.cmd == RSP_VERIFY_READY {
            saw_ready = true;
        }
        eprintln!(
            "verify: poll cmd={:#04x} payload={:02x?}",
            resp.cmd, resp.payload
        );
        if let Some(done) = handle_verify_reply(&resp, on_status)? {
            return Ok((done, saw_ready));
        }
    }

    Err(Error::Transport(
        "verify wait ended without VERIFY_OK / no-match".to_string(),
    ))
}

/// Cancel the in-flight verify. On a scanned no-match, wait for finger-off so the
/// client's next `VerifyStart` can arm a new scan. Matches return immediately.
/// Immediate `0x67` with no READY (missing userid) skips the finger-gone wait so
/// sequential identify can move to the next gallery entry without burning ~8s.
async fn settle_after_result<T, F>(
    transport: &mut T,
    seq: &mut u8,
    matched: bool,
    saw_ready: bool,
    on_status: &mut F,
) where
    T: UsbTransport,
    F: FnMut(FingerStatus),
{
    let _ = cancel(transport, seq).await;
    on_status(FingerStatus::NONE);
    if !matched && saw_ready {
        let _ = wait_finger_gone(transport, on_status).await;
    }
}

/// Poll interrupt/BMKT until a finger-off report, or until [`FINGER_GONE_WAIT`] / transport idle.
async fn wait_finger_gone<T, F>(transport: &mut T, on_status: &mut F) -> Result<()>
where
    T: UsbTransport,
    F: FnMut(FingerStatus),
{
    let deadline = std::time::Instant::now() + FINGER_GONE_WAIT;
    while std::time::Instant::now() < deadline {
        let irq = match transport
            .interrupt_in(
                SynapticsIds::EP_INTERRUPT_IN,
                SynapticsIds::INTERRUPT_MAX_PACKET,
            )
            .await
        {
            // Idle timeout → Ok([]) from the transport (or Err on hard failure): quiet sensor
            // means finger is gone / never present — do not burn FINGER_GONE_WAIT.
            Ok(b) if b.is_empty() => return Ok(()),
            Ok(b) => b,
            Err(_) => return Ok(()),
        };
        if irq.first().copied().unwrap_or(0) & USB_ASYNC_MESSAGE_PENDING == 0 {
            continue;
        }
        transport
            .bulk_out(SynapticsIds::EP_BULK_OUT, &[RAW_POLL_EVENT])
            .await?;
        let poll = transport
            .bulk_in(SynapticsIds::EP_BULK_IN, RESP_READ_MAX)
            .await?;
        let resp = BmktResponse::decode(&poll)?;
        if resp.cmd == EVT_FINGER_REPORT {
            let on = resp.payload.first().copied() == Some(0x01);
            on_status(if on {
                FingerStatus::PRESENT
            } else {
                FingerStatus::NONE
            });
            if !on {
                eprintln!("verify: finger lifted — ready for next attempt");
                return Ok(());
            }
        }
    }
    eprintln!("verify: finger-gone wait timed out — continuing");
    Ok(())
}

fn transport_cancelled(err: &Error) -> bool {
    matches!(err, Error::Transport(msg) if msg.contains("transfer was cancelled"))
}

fn handle_verify_reply<F: FnMut(FingerStatus)>(
    resp: &BmktResponse,
    on_status: &mut F,
) -> Result<Option<bool>> {
    match resp.cmd {
        RSP_VERIFY_READY => {
            on_status(FingerStatus::NEEDED);
        }
        EVT_FINGER_REPORT => {
            let on = resp.payload.first().copied() == Some(0x01);
            on_status(if on {
                FingerStatus::PRESENT
            } else {
                FingerStatus::NONE
            });
        }
        _ => {}
    }
    decode_verify_progress(resp)
}

/// How long we wait for enroll to reach [`RSP_ENROLL_OK`].
const ENROLL_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// Drive one enroll against a freshly generated userid.
///
/// Flow (interop from enroll.usbmon):
/// 1) `EnrollUser` (`0x51`) with [`bmkt_enroll_payload`]
/// 2) wait interrupt → `0xa8` poll → progress (`0x55` / `0x60` / finger) until `0x59`
///
/// # Errors
/// Transport/protocol failures, or enroll wait timeout.
pub async fn enroll_once_with_progress<T, F>(
    transport: &mut T,
    seq: &mut u8,
    userid: &[u8],
    mut on_progress: F,
) -> Result<()>
where
    T: UsbTransport,
    F: FnMut(EnrollProgress),
{
    let payload = bmkt_enroll_payload(userid);
    let resp = framed_cmd(transport, seq, BmktOp::EnrollUser, &payload).await?;
    if resp.cmd != RSP_ENROLL_READY && resp.cmd != RSP_ENROLL_PROGRESS && resp.cmd != RSP_ENROLL_OK
    {
        // Capture always sees READY first; tolerate progress/ok if the sensor races.
        if resp.cmd != EVT_FINGER_REPORT && resp.cmd != RSP_CAPTURE_COMPLETE {
            return Err(Error::Transport(format!(
                "enroll start reply {:#04x}, expected READY {:#04x}",
                resp.cmd, RSP_ENROLL_READY
            )));
        }
    }
    if resp.cmd == RSP_ENROLL_OK {
        on_progress(EnrollProgress::new(ENROLL_STAGES, ENROLL_STAGES));
        return Ok(());
    }
    let mut completed = 0u32;
    on_progress(
        EnrollProgress::new(completed, ENROLL_STAGES).with_finger_status(FingerStatus::NEEDED),
    );

    let deadline = std::time::Instant::now() + ENROLL_WAIT;
    while std::time::Instant::now() < deadline {
        let irq = transport
            .interrupt_in(
                SynapticsIds::EP_INTERRUPT_IN,
                SynapticsIds::INTERRUPT_MAX_PACKET,
            )
            .await?;
        if irq.first().copied().unwrap_or(0) & USB_ASYNC_MESSAGE_PENDING == 0 {
            continue;
        }
        match transport
            .bulk_out(SynapticsIds::EP_BULK_OUT, &[RAW_POLL_EVENT])
            .await
        {
            Ok(()) => {}
            Err(e) if transport_cancelled(&e) => continue,
            Err(e) => return Err(e),
        }
        let poll = match transport
            .bulk_in(SynapticsIds::EP_BULK_IN, RESP_READ_MAX)
            .await
        {
            Ok(b) => b,
            Err(e) if transport_cancelled(&e) => continue,
            Err(e) => return Err(e),
        };
        let resp = BmktResponse::decode(&poll)?;
        match resp.cmd {
            RSP_ENROLL_OK => {
                on_progress(EnrollProgress::new(ENROLL_STAGES, ENROLL_STAGES));
                return Ok(());
            }
            RSP_ENROLL_PROGRESS => {
                let pct = u32::from(resp.payload.first().copied().unwrap_or(0));
                completed = (pct / 10).min(ENROLL_STAGES);
                on_progress(
                    EnrollProgress::new(completed, ENROLL_STAGES)
                        .with_finger_status(FingerStatus::PRESENT),
                );
            }
            RSP_CAPTURE_COMPLETE => {
                on_progress(
                    EnrollProgress::new(completed, ENROLL_STAGES)
                        .with_finger_status(FingerStatus::PRESENT),
                );
            }
            EVT_FINGER_REPORT => {
                let on = resp.payload.first().copied() == Some(0x01);
                on_progress(EnrollProgress::new(completed, ENROLL_STAGES).with_finger_status(
                    if on {
                        FingerStatus::PRESENT
                    } else {
                        FingerStatus::NONE
                    },
                ));
            }
            RSP_ENROLL_READY => {
                on_progress(
                    EnrollProgress::new(completed, ENROLL_STAGES)
                        .with_finger_status(FingerStatus::NEEDED),
                );
            }
            other => {
                eprintln!("enroll: ignoring poll cmd={other:#04x}");
            }
        }
    }
    Err(Error::Transport(
        "enroll wait ended without ENROLL_OK".into(),
    ))
}

/// Delete one on-sensor userid (`DeleteUser` / `0x81`).
///
/// Synchronous in the capture: one framed command → [`RSP_DELETE_OK`], no interrupt wait.
///
/// # Errors
/// Transport failures, or a non-[`RSP_DELETE_OK`] reply.
pub async fn delete_user<T: UsbTransport>(
    transport: &mut T,
    seq: &mut u8,
    userid: &[u8],
) -> Result<()> {
    let payload = bmkt_delete_payload(userid);
    let resp = framed_cmd(transport, seq, BmktOp::DeleteUser, &payload).await?;
    if resp.cmd != RSP_DELETE_OK {
        return Err(Error::Transport(format!(
            "delete reply {:#04x}, expected {:#04x}",
            resp.cmd, RSP_DELETE_OK
        )));
    }
    Ok(())
}
