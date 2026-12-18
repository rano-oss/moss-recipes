// SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! [`SynapticsDevice`]: MoC [`Device`] over BMKT + [`UsbTransport`].

use fprint_core::{
    Device, DeviceFeature, DeviceId, DeviceInfo, DriverId, EnrollProgress, Error, Finger,
    FingerStatus, IdentifyOutcome, Print, Result, ScanType, Template, VerifyOutcome,
};

use crate::moc::synaptics::ids::SynapticsIds;
use crate::moc::synaptics::payload::{
    bmkt_verify_payload_from_fp3_raw, fp3_raw_from_finger_userid, generate_userid,
};
use crate::moc::synaptics::proto::ENROLL_STAGES;
use crate::moc::synaptics::session;
use crate::usb::UsbTransport;

/// Match-on-chip Synaptics reader driven through a [`UsbTransport`].
///
/// Construct with a live [`crate::usb::NusbTransport`] (feature `usb`) or a
/// [`crate::usb::ScriptedTransport`] for offline tests.
pub struct SynapticsDevice<T: UsbTransport> {
    info: DeviceInfo,
    transport: T,
    open: bool,
    /// Next BMKT sequence number. HW-verified: confirmed — capture starts framed cmds at `1`.
    seq: u8,
    /// Set after VerifyUser until [`session::end_session`] parks the sensor.
    needs_teardown: bool,
}

impl<T: UsbTransport> SynapticsDevice<T> {
    /// Wrap an already-opened transport. Call [`Device::open`] before ops.
    ///
    /// `device_id` should be the USB serial (libfprint's storage key); falls back to
    /// [`SynapticsIds::SERIAL`] when empty.
    #[must_use]
    pub fn new(transport: T) -> Self {
        Self::with_device_id(transport, SynapticsIds::SERIAL)
    }

    /// Like [`new`](Self::new) but with an explicit storage/`DeviceInfo` id.
    #[must_use]
    pub fn with_device_id(transport: T, device_id: &str) -> Self {
        let id = if device_id.is_empty() {
            SynapticsIds::SERIAL
        } else {
            device_id
        };
        SynapticsDevice {
            info: device_info(id),
            transport,
            open: false,
            seq: 1,
            needs_teardown: false,
        }
    }

    /// Borrow the underlying transport (tests / bring-up probes).
    #[must_use]
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Mutable transport access for bring-up shells.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    fn guard_open(&self) -> Result<()> {
        if self.open {
            Ok(())
        } else {
            Err(Error::ProtoState)
        }
    }
}

fn device_info(device_id: &str) -> DeviceInfo {
    DeviceInfo::new(
        // Must match libfprint's device_id (USB serial) so `/var/lib/fprint/<user>/synaptics/<id>/`
        // enrollments from the shim keep resolving under native-first dogfood.
        DeviceId::new(device_id),
        DriverId::new("synaptics"),
        "Synaptics BMKT (06cb:0123)",
        ScanType::Press,
        // Verify/identify/enroll/delete proven from usbmon + live verify. STORAGE_LIST still
        // needs a dedicated list capture (list-verify.usbmon has no gallery dump).
        DeviceFeature::VERIFY
            | DeviceFeature::IDENTIFY
            | DeviceFeature::STORAGE
            | DeviceFeature::STORAGE_DELETE,
        ENROLL_STAGES,
    )
}

impl<T: UsbTransport> Device for SynapticsDevice<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    async fn open(&mut self) -> Result<()> {
        if self.open {
            return Err(Error::ProtoState);
        }
        self.seq = 1;
        let _fw = session::bring_up(&mut self.transport, &mut self.seq).await?;
        // SensorInit leaves an active BMKT session; Release must Cancel+SessionFin.
        self.needs_teardown = true;
        self.open = true;
        Ok(())
    }

    async fn close(&mut self) -> Result<()> {
        if self.open {
            if self.needs_teardown {
                // Capture teardown: Cancel + SessionFin. Ignore errors so close always clears state.
                let _ = session::end_session(&mut self.transport, &mut self.seq).await;
                self.needs_teardown = false;
            }
            self.open = false;
        }
        Ok(())
    }

    async fn enroll<F: FnMut(EnrollProgress)>(
        &mut self,
        mut print: Print,
        on_progress: F,
    ) -> Result<Print> {
        self.guard_open()?;
        let finger = print.finger.unwrap_or(Finger::Unknown);
        if finger == Finger::Unknown {
            return Err(Error::Protocol(
                "synaptics enroll requires a concrete finger".into(),
            ));
        }
        let username = print
            .username
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("user");
        let userid = generate_userid(finger, username);
        self.needs_teardown = true;
        session::enroll_once_with_progress(
            &mut self.transport,
            &mut self.seq,
            &userid,
            on_progress,
        )
        .await?;
        print.template = Template::Raw(fp3_raw_from_finger_userid(finger, &userid));
        print.device_stored = true;
        print.finger = Some(finger);
        Ok(print)
    }

    async fn verify_with_status<F: FnMut(FingerStatus)>(
        &mut self,
        enrolled: &Print,
        on_status: F,
    ) -> Result<VerifyOutcome> {
        self.guard_open()?;
        if !enrolled.device_stored {
            return Err(Error::NotSupported);
        }
        let raw = match &enrolled.template {
            Template::Raw(raw) if !raw.is_empty() => raw.as_slice(),
            _ => return Err(Error::NotSupported),
        };
        // Disk FP3 keeps GVariant `(y@ay)`; VERIFY_USER wants bare userid bytes.
        let payload = bmkt_verify_payload_from_fp3_raw(raw)?;
        self.needs_teardown = true;
        let matched = session::verify_once_with_status(
            &mut self.transport,
            &mut self.seq,
            &payload,
            on_status,
        )
        .await?;
        // Cancel happened in verify_once; SessionFin still owed on close/Release.
        Ok(VerifyOutcome::new(matched, None))
    }

    async fn identify_with_status<F: FnMut(FingerStatus)>(
        &mut self,
        gallery: &[Print],
        on_status: F,
    ) -> Result<IdentifyOutcome> {
        self.guard_open()?;
        // Greeter `"any"`: sequential VERIFY_USER per gallery userid. The list-verify
        // `0xe1`/`0xe3` seed path returns `0x63` on this unit and burns subsequent verifies.
        let mut userids = Vec::new();
        let mut index_map = Vec::new();
        for (idx, print) in gallery.iter().enumerate() {
            if !print.device_stored {
                continue;
            }
            let Template::Raw(raw) = &print.template else {
                continue;
            };
            if raw.is_empty() {
                continue;
            }
            match bmkt_verify_payload_from_fp3_raw(raw) {
                Ok(payload) => {
                    userids.push(payload);
                    index_map.push(idx);
                }
                Err(e) => {
                    eprintln!("identify: skip gallery[{idx}]: {e}");
                }
            }
        }
        if userids.is_empty() {
            return Ok(IdentifyOutcome::new(None, None));
        }
        self.needs_teardown = true;
        let hit = session::identify_userids_with_status(
            &mut self.transport,
            &mut self.seq,
            &userids,
            on_status,
        )
        .await?;
        Ok(IdentifyOutcome::new(hit.map(|i| index_map[i]), None))
    }

    async fn list_prints(&mut self) -> Result<Vec<Print>> {
        self.guard_open()?;
        Err(Error::NotSupported)
    }

    async fn delete_print(&mut self, print: &Print) -> Result<()> {
        self.guard_open()?;
        if !print.device_stored {
            return Err(Error::NotSupported);
        }
        let raw = match &print.template {
            Template::Raw(raw) if !raw.is_empty() => raw.as_slice(),
            _ => return Err(Error::NotSupported),
        };
        let userid = bmkt_verify_payload_from_fp3_raw(raw)?;
        self.needs_teardown = true;
        session::delete_user(&mut self.transport, &mut self.seq, &userid).await
    }

    async fn clear_storage(&mut self) -> Result<()> {
        self.guard_open()?;
        Err(Error::NotSupported)
    }

    async fn suspend(&mut self) -> Result<()> {
        // Dropping USB mid-session without SessionFin wedges the next SensorInit after wake.
        // Actor always recover_slot after this; clear needs_teardown so close does not double-send.
        if self.needs_teardown {
            let _ = session::end_session(&mut self.transport, &mut self.seq).await;
            self.needs_teardown = false;
        }
        Ok(())
    }

    async fn resume(&mut self) -> Result<()> {
        Ok(())
    }
}

#[cfg(feature = "usb")]
impl SynapticsDevice<crate::usb::NusbTransport> {
    /// Open the first `06cb:0123` on the bus and claim interface 0.
    ///
    /// # Errors
    /// [`Error::Transport`] if the device is absent or the OS refuses the claim (needs write
    /// access on `/dev/bus/usb/…`; stop `fprintd` and use root or a `uaccess` udev rule).
    pub fn open_usb() -> Result<Self> {
        let transport = crate::usb::NusbTransport::open(SynapticsIds::usb_id())?;
        let serial = transport
            .serial()
            .unwrap_or(SynapticsIds::SERIAL)
            .to_owned();
        Ok(SynapticsDevice::with_device_id(transport, &serial))
    }
}

#[cfg(test)]
mod tests {
    use fprint_core::{
        Device, EnrollProgress, Error, Finger, FingerStatus, Print, Template, VerifyOutcome,
    };
    use fprint_testkit::block_on;

    #[cfg(feature = "usb")]
    use crate::moc::synaptics::ids::SynapticsIds;
    #[cfg(feature = "usb")]
    use crate::moc::synaptics::payload::bmkt_verify_payload_from_fp3_raw;
    use crate::moc::synaptics::proto::{BmktOp, ENROLL_STAGES, RAW_GET_VERSION};
    use crate::moc::synaptics::SynapticsDevice;
    use crate::usb::ScriptedTransport;

    /// Script the capture preamble: version blob + two SensorInit replies.
    fn scripted_bring_up() -> ScriptedTransport {
        let mut t = ScriptedTransport::new();
        // Version blob: 38 bytes; FW 10.1 at offset 10. Trailing zeros pad to VERSION_LEN.
        let mut ver = vec![0u8; 38];
        ver[..32].copy_from_slice(&hex(
            "0000882e8660ecdf33000a01014101c10000191432c95ac30fa9000000000100",
        ));
        t.push_bulk_in(ver);
        t.push_bulk_in(hex("0000fe01130100"));
        t.push_bulk_in(hex("0000fe0212020067"));
        t
    }

    #[test]
    fn open_runs_bring_up_and_close_cancels() {
        let mut t = scripted_bring_up();
        // close() sends Cancel + SessionFin (capture teardown).
        t.push_bulk_in(hex("0000fe034200"));
        t.push_bulk_in(hex("0000fe04a200"));
        let mut dev = SynapticsDevice::new(t);
        block_on(dev.open()).unwrap();
        assert!(matches!(
            block_on(dev.list_prints()).unwrap_err(),
            Error::NotSupported
        ));
        block_on(dev.close()).unwrap();
        let sent = dev.transport().sent();
        assert_eq!(sent[0], vec![RAW_GET_VERSION]);
        assert_eq!(
            sent[1],
            crate::moc::synaptics::proto::BmktRequest::for_op(1, BmktOp::SensorInit, vec![])
                .encode()
                .unwrap()
        );
        assert_eq!(
            sent[2],
            crate::moc::synaptics::proto::BmktRequest::for_op(2, BmktOp::SensorInit, vec![])
                .encode()
                .unwrap()
        );
        assert_eq!(
            sent[3],
            crate::moc::synaptics::proto::BmktRequest::for_op(3, BmktOp::Cancel, vec![])
                .encode()
                .unwrap()
        );
        assert_eq!(
            sent[4],
            crate::moc::synaptics::proto::BmktRequest::for_op(4, BmktOp::SessionFin, vec![])
                .encode()
                .unwrap()
        );
    }

    #[test]
    fn open_waits_out_firmware_below_minimum() {
        let mut t = ScriptedTransport::new();
        // First RAW_GET_VERSION: FW 8.166 (post-sleep boot transition).
        let mut ver_boot = vec![0u8; 38];
        ver_boot[10] = 8;
        ver_boot[11] = 166;
        t.push_bulk_in(ver_boot);
        // Second attempt: healthy 10.1 + SensorInit replies.
        let mut ver = vec![0u8; 38];
        ver[..32].copy_from_slice(&hex(
            "0000882e8660ecdf33000a01014101c10000191432c95ac30fa9000000000100",
        ));
        t.push_bulk_in(ver);
        t.push_bulk_in(hex("0000fe01130100"));
        t.push_bulk_in(hex("0000fe0212020067"));
        let mut dev = SynapticsDevice::new(t);
        block_on(dev.open()).expect("bring_up should wait for FW 10.x");
        let sent = dev.transport().sent();
        assert_eq!(sent[0], vec![RAW_GET_VERSION]);
        assert_eq!(sent[1], vec![RAW_GET_VERSION]);
        assert_eq!(
            sent[2],
            crate::moc::synaptics::proto::BmktRequest::for_op(1, BmktOp::SensorInit, vec![])
                .encode()
                .unwrap()
        );
    }

    #[test]
    fn suspend_sends_session_fin_when_open() {
        let mut t = scripted_bring_up();
        t.push_bulk_in(hex("0000fe034200")); // Cancel
        t.push_bulk_in(hex("0000fe04a200")); // SessionFin
        let mut dev = SynapticsDevice::new(t);
        block_on(dev.open()).unwrap();
        block_on(dev.suspend()).unwrap();
        let sent = dev.transport().sent();
        assert_eq!(
            sent[3],
            crate::moc::synaptics::proto::BmktRequest::for_op(3, BmktOp::Cancel, vec![])
                .encode()
                .unwrap()
        );
        assert_eq!(
            sent[4],
            crate::moc::synaptics::proto::BmktRequest::for_op(4, BmktOp::SessionFin, vec![])
                .encode()
                .unwrap()
        );
        // close must not double-send teardown.
        block_on(dev.close()).unwrap();
        assert_eq!(dev.transport().sent().len(), 5);
    }

    #[test]
    fn delete_print_sends_delete_user() {
        let mut t = scripted_bring_up();
        t.push_bulk_in(hex("0000fe038301014650312d74657374")); // DELETE_OK echo
        t.push_bulk_in(hex("0000fe044200")); // close Cancel
        t.push_bulk_in(hex("0000fe05a200")); // close SessionFin

        let userid = b"FP1-test";
        let mut yay = vec![Finger::RightIndex.as_u8()];
        yay.extend_from_slice(userid);
        yay.push(0);
        yay.extend_from_slice(b"(yay)");

        let mut dev = SynapticsDevice::new(t);
        block_on(dev.open()).unwrap();
        let print = Print::builder()
            .template(Template::Raw(yay))
            .device_stored(true)
            .finger(Finger::RightIndex)
            .build();
        block_on(dev.delete_print(&print)).unwrap();
        let sent = dev.transport().sent();
        let mut expect = vec![0x01];
        expect.extend_from_slice(userid);
        assert_eq!(
            sent[3],
            crate::moc::synaptics::proto::BmktRequest::for_op(3, BmktOp::DeleteUser, expect)
                .encode()
                .unwrap()
        );
        block_on(dev.close()).unwrap();
    }

    #[test]
    fn enroll_drives_progress_and_returns_device_stored_print() {
        let mut t = scripted_bring_up();
        // EnrollUser → READY
        t.push_bulk_in(hex("0000fe035400"));
        // progress 10%, then OK
        t.push_interrupt_in(hex("04000000000000"));
        t.push_bulk_in(hex("0000fe0355010a"));
        t.push_interrupt_in(hex("04000000000000"));
        t.push_bulk_in(hex("0000fe035900")); // ENROLL_OK
        t.push_bulk_in(hex("0000fe044200"));
        t.push_bulk_in(hex("0000fe05a200"));

        let mut dev = SynapticsDevice::new(t);
        block_on(dev.open()).unwrap();
        let mut stages = Vec::new();
        let blank = Print::builder()
            .finger(Finger::RightIndex)
            .username(String::from("user"))
            .build();
        let out = block_on(dev.enroll(blank, |p: EnrollProgress| {
            stages.push(p.completed_stages);
        }))
        .unwrap();
        assert!(out.device_stored);
        assert!(matches!(out.template, Template::Raw(_)));
        assert!(stages.contains(&1)); // 10%
        assert_eq!(*stages.last().unwrap(), ENROLL_STAGES);
        let sent = dev.transport().sent();
        assert_eq!(sent[3][3], BmktOp::EnrollUser.opcode());
        block_on(dev.close()).unwrap();
    }

    #[test]
    fn verify_no_match_via_verify_user() {
        let mut t = scripted_bring_up();
        // Pre-verify Cancel (seq=3) clears leftover busy state, then VERIFY_USER (seq=4).
        t.push_bulk_in(hex("0000fe034200"));
        t.push_bulk_in(hex("0000fe046600"));
        // interrupt pending → finger present event, then no-match fail
        t.push_interrupt_in(hex("04000000000000"));
        t.push_bulk_in(hex("0000fe00910101"));
        t.push_interrupt_in(hex("04000000000000"));
        t.push_bulk_in(hex("0000fe0467020194")); // FAIL, BE 0x0194 = 404 no-match
        // verify_once Cancel, then close SessionFin
        t.push_bulk_in(hex("0000fe054200")); // post-verify Cancel
        t.push_bulk_in(hex("0000fe064200")); // close Cancel
        t.push_bulk_in(hex("0000fe07a200")); // close SessionFin

        let mut dev = SynapticsDevice::new(t);
        block_on(dev.open()).unwrap();
        let mut statuses = Vec::new();
        let userid = b"FP1-00000000-7-824ED9D3-rano".to_vec();
        let enrolled = Print::builder()
            .template(Template::Raw(userid.clone()))
            .device_stored(true)
            .build();
        let out: VerifyOutcome =
            block_on(dev.verify_with_status(&enrolled, |s| statuses.push(s))).unwrap();
        assert!(!out.matched);
        assert_eq!(out.scanned, None);
        assert!(statuses.contains(&FingerStatus::NEEDED));
        assert!(statuses.contains(&FingerStatus::PRESENT));
        let sent = dev.transport().sent();
        let pre_cancel =
            crate::moc::synaptics::proto::BmktRequest::for_op(3, BmktOp::Cancel, vec![])
                .encode()
                .unwrap();
        assert_eq!(sent[3], pre_cancel, "expected Cancel before VERIFY_USER");
        assert_eq!(
            sent[4],
            crate::moc::synaptics::proto::BmktRequest::for_op(4, BmktOp::VerifyUser, userid)
                .encode()
                .unwrap()
        );
        let post_verify_cancel =
            crate::moc::synaptics::proto::BmktRequest::for_op(5, BmktOp::Cancel, vec![])
                .encode()
                .unwrap();
        assert!(
            sent.iter().any(|f| f == &post_verify_cancel),
            "expected Cancel after VERIFY_FAIL; sent={sent:?}"
        );
        block_on(dev.close()).unwrap();
        let sent = dev.transport().sent();
        let close_cancel =
            crate::moc::synaptics::proto::BmktRequest::for_op(6, BmktOp::Cancel, vec![])
                .encode()
                .unwrap();
        let close_fin =
            crate::moc::synaptics::proto::BmktRequest::for_op(7, BmktOp::SessionFin, vec![])
                .encode()
                .unwrap();
        assert_eq!(sent[sent.len() - 2], close_cancel);
        assert_eq!(sent[sent.len() - 1], close_fin);
    }

    #[test]
    fn verify_unwraps_fp3_gvariant_before_verify_user() {
        let mut t = scripted_bring_up();
        t.push_bulk_in(hex("0000fe034200")); // pre-verify Cancel
        t.push_bulk_in(hex("0000fe046600")); // VERIFY_READY
        t.push_interrupt_in(hex("04000000000000"));
        t.push_bulk_in(hex("0000fe046800")); // VERIFY_OK, empty payload
        t.push_bulk_in(hex("0000fe054200")); // post-verify Cancel
        t.push_bulk_in(hex("0000fe064200")); // close Cancel
        t.push_bulk_in(hex("0000fe07a200")); // close SessionFin

        let userid = b"FP1-00000000-7-824ED9D3-rano";
        let mut yay = vec![7u8];
        yay.extend_from_slice(userid);
        let mut inner = yay;
        inner.push(0);
        inner.extend_from_slice(b"(yay)");
        let mut nested = inner;
        nested.push(0);
        nested.extend_from_slice(b"v");

        let mut dev = SynapticsDevice::new(t);
        block_on(dev.open()).unwrap();
        let enrolled = Print::builder()
            .template(Template::Raw(nested))
            .device_stored(true)
            .build();
        let out =
            block_on(dev.verify_with_status(&enrolled, |_| {})).expect("verify with GVariant raw");
        assert!(out.matched);
        let sent = dev.transport().sent();
        assert_eq!(
            sent[4],
            crate::moc::synaptics::proto::BmktRequest::for_op(4, BmktOp::VerifyUser, userid.to_vec())
                .encode()
                .unwrap(),
            "VERIFY_USER must send bare userid, not FP3 GVariant"
        );
        block_on(dev.close()).unwrap();
    }

    #[cfg(feature = "usb")]
    #[test]
    fn live_open_bringup_close_smoke() {
        if std::env::var("FPRINT_LIVE_SMOKE").ok().as_deref() != Some("1") {
            return;
        }
        // Requires exclusive USB access: stop fprintd first, run as root or with uaccess udev.
        let mut dev = SynapticsDevice::open_usb().expect("open usb transport");
        block_on(dev.open()).expect("bmkt bring-up (version + SensorInit x2)");
        eprintln!(
            "live bring-up OK for {:04x}:{:04x}",
            SynapticsIds::VENDOR_ID,
            SynapticsIds::PRODUCT_ID
        );
        block_on(dev.close()).expect("close");
    }

    /// Live verify against an enrolled FP3 print on disk.
    ///
    /// Env:
    /// - `FPRINT_LIVE_VERIFY=1` to enable
    /// - `FPRINT_LIVE_VERIFY_PRINT` = path to `/var/lib/fprint/.../<finger>` FP3 blob
    ///
    /// Place the enrolled finger when prompted. Requires exclusive USB (stop fprintd).
    #[cfg(feature = "usb")]
    #[test]
    fn live_verify_enrolled_finger_smoke() {
        if std::env::var("FPRINT_LIVE_VERIFY").ok().as_deref() != Some("1") {
            return;
        }
        let path = std::env::var("FPRINT_LIVE_VERIFY_PRINT")
            .expect("FPRINT_LIVE_VERIFY_PRINT path to enrolled FP3 print");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
        let enrolled = fprint_fp3::from_bytes(&bytes).expect("decode FP3 print");
        assert!(
            enrolled.device_stored,
            "print at {path} is not device_stored (MoC verify needs on-sensor handle)"
        );
        assert!(
            matches!(enrolled.template, Template::Raw(_)),
            "expected Template::Raw, got {:?}",
            enrolled.template
        );
        // Production verify unwraps GVariant itself — pass the disk print through as-is.
        if let Template::Raw(raw) = &enrolled.template {
            let payload = bmkt_verify_payload_from_fp3_raw(raw).expect("unwrap userid");
            eprintln!(
                "verify payload {} bytes from {path}: {}",
                payload.len(),
                payload.iter().map(|b| format!("{b:02x}")).collect::<String>()
            );
        }

        let mut dev = SynapticsDevice::open_usb().expect("open usb transport");
        block_on(dev.open()).expect("bmkt bring-up");
        eprintln!(
            "*** Place finger {:?} on the sensor — waiting up to ~60s ***",
            enrolled.finger
        );
        // Give the human a beat after the prompt before we start the USB wait loop.
        std::thread::sleep(std::time::Duration::from_secs(3));
        let mut statuses = Vec::new();
        let out = block_on(dev.verify_with_status(&enrolled, |s| {
            eprintln!("finger status: {s:?}");
            statuses.push(s);
        }))
        .expect("live verify");
        eprintln!("live verify matched={}", out.matched);
        assert!(
            out.matched,
            "expected match for enrolled finger; statuses={statuses:?}"
        );
        block_on(dev.close()).expect("close");
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }
}
