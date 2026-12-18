// SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! BMKT framing for Synaptics `06cb:0123`, from usbmon on this host.
//!
//! ## Provenance
//!
//! Wire layout and opcodes below are **interoperability facts** observed in
//! `tests/fixtures/synaptics0123/{list-verify,enroll,delete}.usbmon.txt`.
//! Not transliterated from LGPL sources.
//!
//! ## Request (bulk OUT)
//!
//! ```text
//! a7 fe <seq> <cmd> <len> <payload…>
//! ```
//!
//! HW-verified: confirmed — every framed host command in the capture matches this
//! 5-byte header; `len` equals the payload byte count; total URB length is `5 + len`.
//!
//! ## Response (bulk IN)
//!
//! ```text
//! 00 00 | fe <seq> <cmd> <len> <payload…>
//! ```
//!
//! The leading `00 00` is the sensor firmware reply header; the rest is a normal BMKT
//! message (`fe` + seq + id + length + payload). HW-verified: confirmed against capture
//! lengths (e.g. `0000fe01130100` ⇒ INIT_OK, len=1, payload=`00`).
//!
//! ## Pre-frame version query
//!
//! A single bulk-OUT byte `0x01` elicits a 38-byte bulk-IN blob that is *not* BMKT-framed.
//! Layout after a little-endian `u16` status at offset 0 (observed `00 00` when healthy):
//! - offset 2: `u32` LE build time
//! - offset 6: `u32` LE build number
//! - offset 10..12: firmware major/minor (`0x0a 0x01` = 10.1 on this unit)
//! HW-verified: confirmed major/minor; build field matches the public BMKT version layout.

use fprint_core::{Error, Result};

/// Leading bytes of every framed host request.
///
/// HW-verified: confirmed (`a7 fe` on every `Bo` BMKT URB in the capture).
pub const REQ_MAGIC: [u8; 2] = [0xa7, 0xfe];

/// Leading bytes of every framed sensor response.
///
/// HW-verified: confirmed (`00 00 fe` on every framed `Bi` BMKT URB).
pub const RESP_MAGIC: [u8; 3] = [0x00, 0x00, 0xfe];

/// Raw bulk-OUT byte that asks for the firmware identity blob (not BMKT-framed).
///
/// HW-verified: confirmed — first exchange after SET_CONFIGURATION.
pub const RAW_GET_VERSION: u8 = 0x01;

/// Expected size of the version blob returned after [`RAW_GET_VERSION`].
///
/// HW-verified: confirmed (`C Bi` length 38).
pub const VERSION_LEN: usize = 38;

/// Firmware build number (`u32` LE) lives at this offset in the version blob.
///
/// Public BMKT / libfprint version layout (after `u16` status + `u32` build time).
pub const VERSION_BUILD_OFFSET: usize = 6;

/// Firmware major/minor live at this offset in the version blob.
///
/// HW-verified: confirmed — this unit reports `0x0a 0x01` (10.1).
pub const VERSION_FW_OFFSET: usize = 10;

/// Minimum accepted firmware major (public compatibility floor: 10.1+).
///
/// HW-verified: confirmed on this unit (major 10); floor matches public BMKT docs.
pub const FW_MAJOR_MIN: u8 = 10;

/// Minimum accepted firmware minor when major is [`FW_MAJOR_MIN`] (require 10.1, not 10.0).
pub const FW_MINOR_MIN_FOR_MAJOR_10: u8 = 1;

/// Minimum build number accepted for exactly firmware 10.1.
///
/// Public Synaptics / libfprint compatibility floor (`2989158`). Newer 10.1 builds
/// (this unit: `3399660`) and any version newer than 10.1 pass without this gate.
pub const FW_BUILD_MIN_10_1: u32 = 2_989_158;

/// Raw bulk-OUT poll byte observed during verify waits.
///
/// HW-verified: confirmed on this host (`S Bo ... = a8` between interrupt events).
pub const RAW_POLL_EVENT: u8 = 0xa8;

/// Async-message-pending bit on interrupt endpoint `0x83`.
///
/// When set, the host must send [`RAW_POLL_EVENT`] and bulk-IN the pending BMKT reply.
pub const USB_ASYNC_MESSAGE_PENDING: u8 = 0x04;

/// Response: sensor ready for finger during verify.
pub const RSP_VERIFY_READY: u8 = 0x66;
/// Response: verify failed (payload = BE u16 result code).
pub const RSP_VERIFY_FAIL: u8 = 0x67;
/// Response: verify matched.
pub const RSP_VERIFY_OK: u8 = 0x68;
/// Response: identify failed (same BE result payload as verify-fail).
pub const RSP_ID_FAIL: u8 = 0x63;
/// Response: identify matched.
pub const RSP_ID_OK: u8 = 0x64;
/// Response: image capture finished (progress).
pub const RSP_CAPTURE_COMPLETE: u8 = 0x60;
/// Response: enroll accepted / started (empty payload).
///
/// HW-verified: confirmed — `0000fe035400` after `EnrollUser` in enroll.usbmon.
pub const RSP_ENROLL_READY: u8 = 0x54;
/// Response: enroll progress (`payload[0]` = percent, 0x0a…0x64 in capture).
///
/// HW-verified: confirmed in enroll.usbmon.
pub const RSP_ENROLL_PROGRESS: u8 = 0x55;
/// Response: enroll completed (`payload` = `01` + userid bytes).
///
/// HW-verified: confirmed in enroll.usbmon.
pub const RSP_ENROLL_OK: u8 = 0x59;
/// Response: delete completed (echoes delete payload).
///
/// HW-verified: confirmed — `0x83` after `DeleteUser` in delete.usbmon.
pub const RSP_DELETE_OK: u8 = 0x83;
/// Response: identify ready for finger (after [`BmktOp::IdentifyStart`]).
///
/// HW-verified: confirmed — `0000fe036200` in list-verify.usbmon.
pub const RSP_IDENTIFY_READY: u8 = 0x62;
/// Event: finger on/off report (`payload[0]`: 0=off, 1=on).
pub const EVT_FINGER_REPORT: u8 = 0x91;
/// BMKT result: fingerprint system busy (another op still running).
pub const RESULT_FP_SYSTEM_BUSY: u16 = 102;
/// BMKT result: finger/debris on sensor — remove before this command.
pub const RESULT_SENSOR_STIMULUS: u16 = 213;
/// BMKT result: no matching template (VERIFY_FAIL / ID_FAIL).
pub const RESULT_FP_NO_MATCH: u16 = 404;
/// BMKT result: userid / template record not in on-sensor DB.
pub const RESULT_FP_NO_RECORD: u16 = 504;

/// Stages reported by enroll progress percents `10..=100` step 10 on this unit.
///
/// HW-verified: confirmed — ten `0x55` reports in enroll.usbmon.
pub const ENROLL_STAGES: u32 = 10;

/// Fixed 2-byte prefix before userid in [`BmktOp::EnrollUser`] payloads.
///
/// HW-verified: confirmed — `a7fe0351 1e 0001` + userid in enroll.usbmon (right-little).
pub const ENROLL_USER_PREFIX: [u8; 2] = [0x00, 0x01];

/// Fixed 1-byte prefix before userid in [`BmktOp::DeleteUser`] payloads.
///
/// HW-verified: confirmed — `a7fe0381 1d 01` + userid in delete.usbmon.
pub const DELETE_USER_PREFIX: [u8; 1] = [0x01];

/// Framed opcodes observed talking to this sensor.
///
/// Names are descriptive from position in the session, not copied from LGPL headers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum BmktOp {
    /// Post-version bring-up. Capture: `a7feXX11 00` → `0000feXX 12|13 …`.
    ///
    /// HW-verified: confirmed opcode `0x11`.
    SensorInit = 0x11,
    /// Verify against one on-sensor user-id (`payload` = userid bytes only).
    ///
    /// Interop: `0x65` → ready `0x66` / fail `0x67` / ok `0x68`.
    VerifyUser = 0x65,
    /// Enroll a new on-sensor user (`payload` = [`ENROLL_USER_PREFIX`] + userid).
    ///
    /// HW-verified: confirmed — `0x51` → [`RSP_ENROLL_READY`] / progress / [`RSP_ENROLL_OK`].
    EnrollUser = 0x51,
    /// Delete one on-sensor user (`payload` = [`DELETE_USER_PREFIX`] + userid).
    ///
    /// HW-verified: confirmed — `0x81` → [`RSP_DELETE_OK`] in delete.usbmon.
    DeleteUser = 0x81,
    /// Seed / bind one gallery userid before identify (`list-verify.usbmon`).
    ///
    /// HW-verified: confirmed — `0xe1` → `0xe2` with payload `02 01 <len> <userid>`.
    SeedUser = 0xe1,
    /// Start identify wait (`list-verify.usbmon`).
    ///
    /// HW-verified: confirmed — `0xe3` → ready `0x62`; progress uses ID_OK/`0x64` / ID_FAIL/`0x63`.
    IdentifyStart = 0xe3,
    /// Cancel in-flight wait.
    ///
    /// HW-verified: confirmed opcode `0x41` → response `0x42`.
    Cancel = 0x41,
    /// Trailing session command after cancel in the capture.
    ///
    /// HW-verified: confirmed opcode `0xa1` → response `0xa2`.
    SessionFin = 0xa1,
}

/// Decoded finger-presence event from interrupt endpoint `0x83`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FingerEvent {
    /// Sensor requests finger placement.
    Needed,
    /// Sensor reports finger present.
    Present,
    /// Sensor reports finger removed / idle.
    Removed,
}

impl BmktOp {
    /// On-wire opcode byte.
    #[must_use]
    pub const fn opcode(self) -> u8 {
        self as u8
    }
}

/// A host→sensor BMKT request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BmktRequest {
    /// Sequence number pairing this request with its response.
    pub seq: u8,
    /// Command opcode.
    pub cmd: u8,
    /// Command payload (may be empty).
    pub payload: Vec<u8>,
}

/// A sensor→host BMKT response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BmktResponse {
    /// Sequence number matching the request.
    pub seq: u8,
    /// Response opcode / status discriminator.
    pub cmd: u8,
    /// Response payload (may be empty).
    pub payload: Vec<u8>,
}

impl BmktRequest {
    /// Build a request for a named op.
    #[must_use]
    pub fn for_op(seq: u8, op: BmktOp, payload: Vec<u8>) -> Self {
        BmktRequest {
            seq,
            cmd: op.opcode(),
            payload,
        }
    }

    /// Encode to bulk-OUT bytes.
    ///
    /// # Errors
    /// [`Error::Transport`] if the payload length exceeds `u8::MAX`.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let len = u8::try_from(self.payload.len()).map_err(|_| {
            Error::Transport(format!(
                "BMKT payload {} bytes exceeds u8 length field",
                self.payload.len()
            ))
        })?;
        let mut out = Vec::with_capacity(5 + self.payload.len());
        out.extend_from_slice(&REQ_MAGIC);
        out.push(self.seq);
        out.push(self.cmd);
        out.push(len);
        out.extend_from_slice(&self.payload);
        Ok(out)
    }
}

impl BmktResponse {
    /// Parse bulk-IN bytes into a framed response.
    ///
    /// Layout: `00 00 | fe <seq> <cmd> <len> <payload…>` (firmware header + BMKT message).
    ///
    /// # Errors
    /// [`Error::Transport`] if the buffer is too short, magic mismatches, or length disagrees.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        // 2-byte FW header + 4-byte BMKT header
        if bytes.len() < 6 {
            return Err(Error::Transport(format!(
                "BMKT response too short ({} bytes)",
                bytes.len()
            )));
        }
        if bytes[..3] != RESP_MAGIC {
            return Err(Error::Transport(format!(
                "BMKT response magic {:02x?} (want {RESP_MAGIC:02x?})",
                &bytes[..3]
            )));
        }
        let seq = bytes[3];
        let cmd = bytes[4];
        let len = usize::from(bytes[5]);
        let need = 6 + len;
        if bytes.len() < need {
            return Err(Error::Transport(format!(
                "BMKT response truncated: have {}, need {need} (len={len})",
                bytes.len()
            )));
        }
        Ok(BmktResponse {
            seq,
            cmd,
            payload: bytes[6..need].to_vec(),
        })
    }
}

/// Parsed fields from a [`RAW_GET_VERSION`] reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirmwareVersion {
    /// Firmware major (offset [`VERSION_FW_OFFSET`]).
    pub major: u8,
    /// Firmware minor (offset [`VERSION_FW_OFFSET`] + 1).
    pub minor: u8,
    /// Build number (`u32` LE at [`VERSION_BUILD_OFFSET`]).
    pub build: u32,
}

/// Parse major/minor/build from a [`RAW_GET_VERSION`] reply.
///
/// # Errors
/// [`Error::Transport`] if the blob is shorter than [`VERSION_FW_OFFSET`] + 2.
pub fn parse_firmware_version(version_blob: &[u8]) -> Result<FirmwareVersion> {
    let need = VERSION_FW_OFFSET + 2;
    if version_blob.len() < need {
        return Err(Error::Transport(format!(
            "version blob {} bytes (need ≥ {need})",
            version_blob.len()
        )));
    }
    // Build is only meaningful when the full field is present; short blobs still expose maj/min.
    let build = if version_blob.len() >= VERSION_BUILD_OFFSET + 4 {
        u32::from_le_bytes([
            version_blob[VERSION_BUILD_OFFSET],
            version_blob[VERSION_BUILD_OFFSET + 1],
            version_blob[VERSION_BUILD_OFFSET + 2],
            version_blob[VERSION_BUILD_OFFSET + 3],
        ])
    } else {
        0
    };
    Ok(FirmwareVersion {
        major: version_blob[VERSION_FW_OFFSET],
        minor: version_blob[VERSION_FW_OFFSET + 1],
        build,
    })
}

/// Reject firmware older than the public 10.1 / build-2989158 floor.
///
/// Accepts 10.1 with [`FW_BUILD_MIN_10_1`] or newer, and any version newer than 10.1.
/// Post-sleep boot transitions that report major < 10 fail here so [`bring_up`](super::session::bring_up)
/// can wait them out.
///
/// # Errors
/// [`Error::Transport`] on parse failure or unsupported version/build.
pub fn check_firmware(version_blob: &[u8]) -> Result<(u8, u8)> {
    let fw = parse_firmware_version(version_blob)?;
    let too_old_version = fw.major < FW_MAJOR_MIN
        || (fw.major == FW_MAJOR_MIN && fw.minor < FW_MINOR_MIN_FOR_MAJOR_10);
    if too_old_version {
        return Err(Error::Transport(format!(
            "firmware {}.{}.{} below minimum {FW_MAJOR_MIN}.{FW_MINOR_MIN_FOR_MAJOR_10}",
            fw.major, fw.minor, fw.build
        )));
    }
    if fw.major == 10 && fw.minor == 1 && fw.build < FW_BUILD_MIN_10_1 {
        return Err(Error::Transport(format!(
            "firmware 10.1 build {} below minimum {FW_BUILD_MIN_10_1}",
            fw.build
        )));
    }
    Ok((fw.major, fw.minor))
}

/// Decode one interrupt payload from endpoint `0x83` into a finger event.
///
/// HW-verified: confirmed on `06cb:0123` from verify-no-match capture:
/// - `06 00 00 00 00 00 00` => needed
/// - `06 00 00 00 00 01 00` => present
/// - `05 00 00 00 00 01 00` => removed
#[must_use]
pub fn decode_finger_event(bytes: &[u8]) -> Option<FingerEvent> {
    match bytes {
        [0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00] => Some(FingerEvent::Needed),
        [0x06, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00] => Some(FingerEvent::Present),
        [0x05, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00] => Some(FingerEvent::Removed),
        _ => None,
    }
}

/// Interpret one BMKT reply during [`BmktOp::VerifyUser`].
///
/// Returns:
/// - `Some(true)`  => [`RSP_VERIFY_OK`]
/// - `Some(false)` => [`RSP_VERIFY_FAIL`] with [`RESULT_FP_NO_MATCH`] / [`RESULT_FP_NO_RECORD`]
/// - `None`        => progress / finger event / ready (keep waiting)
///
/// # Errors
/// Transport decode failures, [`Error::Busy`] for [`RESULT_FP_SYSTEM_BUSY`],
/// [`Error::RetryScan`] for [`RESULT_SENSOR_STIMULUS`], or other VERIFY_FAIL codes.
pub fn decode_verify_progress(resp: &BmktResponse) -> Result<Option<bool>> {
    match resp.cmd {
        RSP_VERIFY_OK | RSP_ID_OK => Ok(Some(true)),
        RSP_VERIFY_FAIL | RSP_ID_FAIL => {
            if resp.payload.len() < 2 {
                return Err(Error::Transport(format!(
                    "fail reply {:#04x} payload shorter than 2 bytes",
                    resp.cmd
                )));
            }
            let code = u16::from(resp.payload[0]) << 8 | u16::from(resp.payload[1]);
            match code {
                RESULT_FP_NO_MATCH | RESULT_FP_NO_RECORD => Ok(Some(false)),
                RESULT_FP_SYSTEM_BUSY => Err(Error::Busy),
                RESULT_SENSOR_STIMULUS => Err(Error::RetryScan(
                    fprint_core::RetryReason::RemoveAndRetry,
                )),
                other => Err(Error::Transport(format!(
                    "fail reply {:#04x} result {other}",
                    resp.cmd
                ))),
            }
        }
        RSP_VERIFY_READY | RSP_IDENTIFY_READY | RSP_CAPTURE_COMPLETE | EVT_FINGER_REPORT => {
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// Extract a matched userid from an identify-ok reply payload, when present.
///
/// Enroll-ok / delete-ok echo `01` + userid; identify-ok may do the same. Bare userid
/// (no `01` prefix) is also accepted. Returns `None` if the payload is empty or unusable.
#[must_use]
pub fn identify_matched_userid(resp: &BmktResponse) -> Option<Vec<u8>> {
    if resp.cmd != RSP_ID_OK {
        return None;
    }
    if resp.payload.is_empty() {
        return None;
    }
    if resp.payload[0] == 0x01 && resp.payload.len() > 1 {
        return Some(resp.payload[1..].to_vec());
    }
    if resp.payload.starts_with(b"FP1-") {
        return Some(resp.payload.clone());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_init_matches_capture() {
        let req = BmktRequest::for_op(1, BmktOp::SensorInit, Vec::new());
        assert_eq!(req.encode().unwrap(), vec![0xa7, 0xfe, 0x01, 0x11, 0x00]);
        let req2 = BmktRequest::for_op(2, BmktOp::SensorInit, Vec::new());
        assert_eq!(req2.encode().unwrap(), vec![0xa7, 0xfe, 0x02, 0x11, 0x00]);
    }

    #[test]
    fn decode_init_responses_from_capture() {
        let r = BmktResponse::decode(&hex("0000fe01130100")).unwrap();
        assert_eq!(r.seq, 1);
        assert_eq!(r.cmd, 0x13);
        assert_eq!(r.payload, vec![0x00]);

        let r = BmktResponse::decode(&hex("0000fe0212020067")).unwrap();
        assert_eq!(r.seq, 2);
        assert_eq!(r.cmd, 0x12);
        assert_eq!(r.payload, vec![0x00, 0x67]);

        let r = BmktResponse::decode(&hex("0000fe03e200")).unwrap();
        assert_eq!((r.seq, r.cmd, r.payload), (3, 0xe2, Vec::<u8>::new()));

        let r = BmktResponse::decode(&hex("0000fe044200")).unwrap();
        assert_eq!((r.seq, r.cmd, r.payload), (4, 0x42, Vec::<u8>::new()));
    }

    #[test]
    fn encode_cancel_and_fin() {
        assert_eq!(
            BmktRequest::for_op(4, BmktOp::Cancel, Vec::new())
                .encode()
                .unwrap(),
            vec![0xa7, 0xfe, 0x04, 0x41, 0x00]
        );
        assert_eq!(
            BmktRequest::for_op(5, BmktOp::SessionFin, Vec::new())
                .encode()
                .unwrap(),
            vec![0xa7, 0xfe, 0x05, 0xa1, 0x00]
        );
    }

    #[test]
    fn firmware_10_1_from_capture_prefix() {
        // First 32 of 38 bytes (usbmon text truncates); enough for the FW fields.
        // build_num LE at offset 6: ec df 33 00 → 3399660 (≥ 2989158).
        let blob = hex("0000882e8660ecdf33000a01014101c10000191432c95ac30fa9000000000100");
        let fw = parse_firmware_version(&blob).unwrap();
        assert_eq!((fw.major, fw.minor, fw.build), (10, 1, 3_399_660));
        let (maj, min) = check_firmware(&blob).unwrap();
        assert_eq!((maj, min), (10, 1));
    }

    #[test]
    fn reject_firmware_10_1_with_old_build() {
        let mut blob = hex("0000882e8660ecdf33000a01014101c10000191432c95ac30fa9000000000100");
        // build 2989157 just under the floor.
        blob[6..10].copy_from_slice(&2_989_157u32.to_le_bytes());
        let err = check_firmware(&blob).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("below minimum"), "{msg}");
        assert!(msg.contains("2989158") || msg.contains(&FW_BUILD_MIN_10_1.to_string()), "{msg}");
    }

    #[test]
    fn accept_firmware_newer_than_10_1_without_build_gate() {
        let mut blob = hex("0000882e8660ecdf33000a01014101c10000191432c95ac30fa9000000000100");
        blob[VERSION_FW_OFFSET] = 10;
        blob[VERSION_FW_OFFSET + 1] = 2;
        blob[6..10].copy_from_slice(&1u32.to_le_bytes()); // low build ignored for 10.2
        assert!(check_firmware(&blob).is_ok());
    }

    #[test]
    fn reject_firmware_10_0() {
        let mut blob = hex("0000882e8660ecdf33000a01014101c10000191432c95ac30fa9000000000100");
        blob[VERSION_FW_OFFSET + 1] = 0;
        let err = check_firmware(&blob).unwrap_err();
        assert!(err.to_string().contains("below minimum"));
    }

    #[test]
    fn reject_bad_magic() {
        assert!(BmktResponse::decode(&[0, 0, 0, 1, 2]).is_err());
        assert!(BmktResponse::decode(&[1, 2, 3]).is_err());
    }

    #[test]
    fn decode_interrupt_events() {
        assert_eq!(
            decode_finger_event(&hex("06000000000000")),
            Some(FingerEvent::Needed)
        );
        assert_eq!(
            decode_finger_event(&hex("06000000000100")),
            Some(FingerEvent::Present)
        );
        assert_eq!(
            decode_finger_event(&hex("05000000000100")),
            Some(FingerEvent::Removed)
        );
    }

    #[test]
    fn decode_verify_ok_and_no_match() {
        let ok = BmktResponse::decode(&hex("0000fe036800")).unwrap();
        assert_eq!(decode_verify_progress(&ok).unwrap(), Some(true));

        // VERIFY_FAIL, BE result 404 (FP_NO_MATCH)
        let fail = BmktResponse::decode(&hex("0000fe0367020194")).unwrap();
        assert_eq!(decode_verify_progress(&fail).unwrap(), Some(false));

        // VERIFY_FAIL, BE result 102 (SYSTEM_BUSY)
        let busy = BmktResponse::decode(&hex("0000fe0367020066")).unwrap();
        assert!(matches!(
            decode_verify_progress(&busy),
            Err(Error::Busy)
        ));

        let ready = BmktResponse::decode(&hex("0000fe036600")).unwrap();
        assert_eq!(decode_verify_progress(&ready).unwrap(), None);
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }
}
