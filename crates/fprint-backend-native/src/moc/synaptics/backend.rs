// SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! [`SynapticsBackend`]: enumerate / open the machine-local `06cb:0123` reader.
//!
//! Used directly by native-only `fprintd` builds (`--no-default-features` / `FPRINT_NATIVE_ONLY=1`).
//! With the shim feature, `FPRINT_NATIVE_SYNAPTICS=1` prefers this backend inside
//! `fprint_integration::CompositeBackend` for the same USB id.

use fprint_core::{Backend, Device, DeviceId, Error, Result};

use crate::moc::synaptics::device::SynapticsDevice;
use crate::moc::synaptics::ids::SynapticsIds;
use crate::usb::{list_usb_devices, NusbTransport};

/// Backend that surfaces only this host's Synaptics BMKT sensor.
#[derive(Clone, Copy, Debug, Default)]
pub struct SynapticsBackend;

impl SynapticsBackend {
    /// Construct the singleton backend.
    #[must_use]
    pub const fn new() -> Self {
        SynapticsBackend
    }

    /// Whether `id` is this machine's Synaptics reader (USB serial / libfprint device_id).
    #[must_use]
    pub fn owns_id(id: &DeviceId) -> bool {
        let s = id.as_str();
        s == SynapticsIds::SERIAL
            || list_usb_devices()
                .ok()
                .into_iter()
                .flatten()
                .any(|d| SynapticsIds::matches(d.id.vid, d.id.pid) && d.serial.as_deref() == Some(s))
    }
}

impl Backend for SynapticsBackend {
    type Device = SynapticsDevice<NusbTransport>;

    async fn enumerate(&self) -> Result<Vec<Self::Device>> {
        let present = list_usb_devices()?
            .into_iter()
            .any(|d| SynapticsIds::matches(d.id.vid, d.id.pid));
        if !present {
            return Ok(Vec::new());
        }
        // Opening claims the interface — enumerate returns at most one claimed device.
        match SynapticsDevice::open_usb() {
            Ok(dev) => Ok(vec![dev]),
            Err(Error::Transport(e)) => {
                eprintln!("synaptics native: open_usb at enumerate failed: {e}");
                Ok(Vec::new())
            }
            Err(e) => Err(e),
        }
    }

    async fn open(&self, id: &DeviceId) -> Result<Self::Device> {
        if !Self::owns_id(id) {
            return Err(Error::NotFound);
        }
        let dev = SynapticsDevice::open_usb()?;
        // `info` is also a field name; call the Device method explicitly.
        if Device::info(&dev).id.as_str() != id.as_str() {
            return Err(Error::NotFound);
        }
        Ok(dev)
    }
}
