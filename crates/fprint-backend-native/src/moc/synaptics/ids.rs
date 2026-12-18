// SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! USB identity and endpoints for Synaptics `06cb:0123` on this host.
//!
//! Every constant below carries `HW-verified: confirmed` with the observation that vouched for it.
//! Wider Synaptics PID families are intentionally out of scope — this driver is machine-local.

use crate::usb::UsbId;

/// Confirmed USB identity / endpoint layout for one physical reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SynapticsIds;

impl SynapticsIds {
    /// USB vendor id: Synaptics, Inc.
    ///
    /// HW-verified: confirmed `lsusb` / sysfs `idVendor` on this host (2026-11-29).
    pub const VENDOR_ID: u16 = 0x06cb;

    /// USB product id of this machine's sensor.
    ///
    /// HW-verified: confirmed `lsusb` / sysfs `idProduct` = `0123` (2026-11-29).
    pub const PRODUCT_ID: u16 = 0x0123;

    /// USB serial string — also libfprint's `device_id` / `/var/lib/fprint/.../<id>/` component.
    ///
    /// HW-verified: confirmed `lsusb -v` / sysfs `serial` = `9c2341913ca5` (2026-11-29).
    pub const SERIAL: &str = "9c2341913ca5";

    /// Bulk-out endpoint (host → sensor command channel).
    ///
    /// HW-verified: confirmed sysfs `ep_01` Bulk OUT, `wMaxPacketSize=0x40` (2026-11-29).
    pub const EP_BULK_OUT: u8 = 0x01;

    /// Bulk-in endpoint (sensor → host response channel).
    ///
    /// HW-verified: confirmed sysfs `ep_81` Bulk IN, `wMaxPacketSize=0x40` (2026-11-29).
    pub const EP_BULK_IN: u8 = 0x81;

    /// Interrupt-in endpoint (sensor → host async events, e.g. finger presence).
    ///
    /// HW-verified: confirmed sysfs `ep_83` Interrupt IN, `wMaxPacketSize=0x08`, `bInterval=4`
    /// (2026-11-29).
    pub const EP_INTERRUPT_IN: u8 = 0x83;

    /// Bulk max packet size (bytes).
    ///
    /// HW-verified: confirmed `wMaxPacketSize=0x40` on both bulk endpoints (2026-11-29).
    pub const BULK_MAX_PACKET: usize = 64;

    /// Interrupt max packet size (bytes).
    ///
    /// HW-verified: confirmed `wMaxPacketSize=0x08` on ep `0x83` (2026-11-29).
    pub const INTERRUPT_MAX_PACKET: usize = 8;

    /// USB interface number claimed for BMKT traffic.
    ///
    /// HW-verified: confirmed single interface `0` on configuration 1 (2026-11-29).
    pub const INTERFACE: u8 = 0;

    /// Canonical [`UsbId`] for enumeration / open.
    #[must_use]
    pub const fn usb_id() -> UsbId {
        UsbId {
            vid: Self::VENDOR_ID,
            pid: Self::PRODUCT_ID,
        }
    }

    /// Whether `(vid, pid)` is this machine-local target.
    #[must_use]
    pub const fn matches(vid: u16, pid: u16) -> bool {
        vid == Self::VENDOR_ID && pid == Self::PRODUCT_ID
    }
}

#[cfg(test)]
mod tests {
    use super::SynapticsIds;

    #[test]
    fn machine_local_identity() {
        assert!(SynapticsIds::matches(0x06cb, 0x0123));
        assert!(!SynapticsIds::matches(0x06cb, 0x0124));
        assert_eq!(SynapticsIds::usb_id().vid, 0x06cb);
        assert_eq!(SynapticsIds::usb_id().pid, 0x0123);
        assert_eq!(SynapticsIds::SERIAL, "9c2341913ca5");
    }
}
