// SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Best-effort USB recovery for a wedged Synaptics `06cb:0123` fingerprint reader.
//!
//! Prefer [`usb_reset_synaptics_0123`] (real USB bus reset via `nusb`) after sleep/wake Open
//! failures. Sysfs `authorized` cycling ([`reauth_synaptics_0123`]) is a last resort — mid-boot
//! reauth is what hard-wedges this sensor into firmware 0.0 / stall loops that need a reboot.
//!
//! Callers must drop any open USB handle before reset/reauth. Failures are logged and ignored:
//! recovery is best-effort and must never block sleep/resume or Claim forever.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use fprint_backend_native::SynapticsIds;

const VID: &str = "06cb";
const PID: &str = "0123";

/// USB bus-reset Synaptics `06cb:0123` and wait for it to reappear.
///
/// Returns `true` when a matching device was reset and re-enumerated.
#[must_use]
pub fn usb_reset_synaptics_0123() -> bool {
    let ok = fprint_backend_native::reset_usb_device(SynapticsIds::usb_id());
    if ok {
        tracing::warn!("usb recover: USB-reset Synaptics 06cb:0123");
    } else {
        tracing::debug!("usb recover: USB-reset Synaptics 06cb:0123 failed or device absent");
    }
    ok
}

/// Re-authorize every USB device matching Synaptics `06cb:0123`.
///
/// Last resort after [`usb_reset_synaptics_0123`] fails. Prefer not calling this on the
/// firmware-below-minimum path — it interrupts BMKT boot.
///
/// Returns how many sysfs nodes were toggled (0 if none found or all writes failed).
pub fn reauth_synaptics_0123() -> usize {
    let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") else {
        tracing::debug!("usb recover: cannot read /sys/bus/usb/devices");
        return 0;
    };

    let mut n = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_target(&path) {
            continue;
        }
        if cycle_authorized(&path) {
            n += 1;
        }
    }
    if n > 0 {
        // Longer settle than the old 30ms — BMKT firmware needs time after re-enum.
        thread::sleep(Duration::from_millis(200));
        tracing::warn!("usb recover: re-authorized {n} Synaptics 06cb:0123 node(s)");
    }
    n
}

fn is_target(path: &Path) -> bool {
    let vid = fs::read_to_string(path.join("idVendor")).unwrap_or_default();
    let pid = fs::read_to_string(path.join("idProduct")).unwrap_or_default();
    vid.trim() == VID && pid.trim() == PID
}

fn cycle_authorized(path: &Path) -> bool {
    let auth = path.join("authorized");
    let power = path.join("power/control");
    let _ = fs::write(&power, b"on");
    if fs::write(&auth, b"0").is_err() {
        tracing::debug!("usb recover: failed to deauthorize {}", path.display());
        return false;
    }
    thread::sleep(Duration::from_millis(150));
    if fs::write(&auth, b"1").is_err() {
        tracing::warn!("usb recover: failed to reauthorize {}", path.display());
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::is_target;
    use std::path::Path;

    #[test]
    fn non_usb_path_is_not_target() {
        assert!(!is_target(Path::new("/tmp/does-not-exist-usb")));
    }
}
