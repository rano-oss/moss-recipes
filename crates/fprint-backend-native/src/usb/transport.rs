// SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! [`UsbTransport`]: the minimal async bulk/control seam the USB driver drives.
//!
//! The driver ([`super::source::UsbFrameSource`]) speaks only these three methods; what carries the
//! bytes is a parameter. The real carrier is [`NusbTransport`] over [`nusb`], compiled only under
//! `#[cfg(feature = "usb")]` so a default build has no USB dependency; a scripted mock over the same
//! trait exercises the driver offline (see the `mock_tests` module).
//!
//! **Hardware verification.** [`NusbTransport`]'s method bodies map onto `nusb` 0.2's transfer API,
//! but no byte of real I/O — nor the precise `nusb` call shapes — can be confirmed without a
//! physical Validity sensor. The whole `NusbTransport` block is therefore marked "HW-verified:
//! required": it is the best compilable rendering of the intended calls, to be reconciled against
//! hardware. Nothing above it (the trait, the protocol, the driver) depends on that reconciliation.

use fprint_core::Result;

/// An async USB bulk/control/interrupt transport.
///
/// `async fn` in this trait is deliberate and mirrors [`fprint_core::Device`] and
/// [`crate::FrameSource`]: the driver is generic over a concrete transport (static dispatch), so no
/// caller ever needs a `+ Send` bound and the desugared return type never has to be named. The
/// `async_fn_in_trait` lint's `Send`-bound caveat therefore does not apply here.
///
/// Interrupt IN is part of the seam because match-on-chip sensors (Synaptics BMKT) deliver
/// asynchronous finger-presence events on a dedicated interrupt endpoint; host-image drivers can
/// leave it unused.
#[expect(async_fn_in_trait)] // Static dispatch (no `+ Send` needed), same rationale as `fprint_core::Device`.
pub trait UsbTransport {
    /// Write `data` to bulk-out endpoint `ep`.
    async fn bulk_out(&mut self, ep: u8, data: &[u8]) -> Result<()>;

    /// Read up to `len` bytes from bulk-in endpoint `ep`, returning what arrived.
    async fn bulk_in(&mut self, ep: u8, len: usize) -> Result<Vec<u8>>;

    /// Read up to `len` bytes from interrupt-in endpoint `ep`, returning what arrived.
    async fn interrupt_in(&mut self, ep: u8, len: usize) -> Result<Vec<u8>>;

    /// Issue a control transfer. `request_type` is the raw USB `bmRequestType` byte; its direction
    /// bit selects an IN or OUT transfer. For an OUT transfer `data` is the payload and the returned
    /// vector is empty; for an IN transfer `data.len()` is the number of bytes requested and the
    /// returned vector is the response.
    async fn control(
        &mut self,
        request_type: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &[u8],
    ) -> Result<Vec<u8>>;
}

// --- Live bus enumeration (feature-gated) --------------------------------------------------------

/// A USB device present on the bus, as [`list_usb_devices`] reports it.
///
/// Enough to identify and label a device — its [`UsbId`](super::UsbId) plus the manufacturer/product
/// descriptor strings when the OS exposes them — without opening it. Unlike the transfer path, plain
/// enumeration touches no endpoint, so this is verifiable on any host with USB devices attached.
#[cfg(feature = "usb")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbDeviceInfo {
    /// The device's `(vid, pid)`.
    pub id: super::UsbId,
    /// The USB manufacturer-descriptor string, when the OS exposes it.
    pub manufacturer: Option<String>,
    /// The USB product-descriptor string, when the OS exposes it.
    pub product: Option<String>,
    /// The USB serial-descriptor string, when the OS exposes it.
    pub serial: Option<String>,
}

/// Enumerate the USB devices currently attached to the bus.
///
/// A read-only listing over [`nusb::list_devices`] — it opens nothing and streams no bytes, so it
/// needs no specific sensor and runs on any host. `fpdev probe` uses it to classify every attached
/// device against the interoperability database.
///
/// # Errors
/// [`fprint_core::Error::Transport`] if the platform USB backend cannot enumerate the bus.
#[cfg(feature = "usb")]
pub fn list_usb_devices() -> Result<Vec<UsbDeviceInfo>> {
    use nusb::MaybeFuture;
    let devices = nusb::list_devices()
        .wait()
        .map_err(|e| fprint_core::Error::Transport(format!("list USB devices: {e}")))?;
    Ok(devices
        .map(|d| UsbDeviceInfo {
            id: super::UsbId {
                vid: d.vendor_id(),
                pid: d.product_id(),
            },
            manufacturer: d.manufacturer_string().map(str::to_owned),
            product: d.product_string().map(str::to_owned),
            serial: d.serial_number().map(str::to_owned),
        })
        .collect())
}

// --- Real nusb-backed transport (feature-gated; hardware-only verification) ----------------------

/// How long a transfer waits before `nusb` reports a timeout.
///
/// Short on purpose: a wedged `06cb:0123` after sleep used to sit here for 5s per failed
/// Claim Open (greeter "Preparing…"). BMKT commands and interrupt polls are fast when the
/// reader is healthy; the verify loop retries interrupt-in until its own deadline.
#[cfg(feature = "usb")]
const USB_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(800);

/// Round an IN transfer length up to a multiple of `packet`.
///
/// Linux/`nusb` reject bulk/interrupt IN URBs whose requested length is not a multiple of the
/// endpoint max-packet size (`EINVAL` / "invalid or unsupported argument").
#[cfg(feature = "usb")]
fn round_up_packet(len: usize, packet: usize) -> usize {
    if packet == 0 {
        return len;
    }
    len.div_ceil(packet) * packet
}

/// A [`UsbTransport`] over a claimed [`nusb::Interface`].
///
/// HW-verified: confirmed open/claim + bulk IN length rounding against Synaptics `06cb:0123`.
#[cfg(feature = "usb")]
pub struct NusbTransport {
    iface: nusb::Interface,
    /// USB serial string captured at open (when the OS exposes it).
    serial: Option<String>,
}

#[cfg(feature = "usb")]
impl NusbTransport {
    /// Wrap an already-claimed interface (no serial metadata).
    pub fn new(iface: nusb::Interface) -> Self {
        NusbTransport {
            iface,
            serial: None,
        }
    }

    /// USB serial captured when this transport was opened, if available.
    #[must_use]
    pub fn serial(&self) -> Option<&str> {
        self.serial.as_deref()
    }

    /// Open the first bus device matching `id`, select configuration 1, and claim interface 0.
    ///
    /// Uses [`nusb::Device::detach_and_claim_interface`] so a leftover kernel driver does not
    /// block exclusive access. Configuration 1 is the only config on `06cb:0123`.
    ///
    /// # Errors
    /// [`fprint_core::Error::Transport`] if no matching device is present, or the OS refuses the
    /// open or the interface claim.
    pub fn open(id: super::UsbId) -> Result<Self> {
        use nusb::MaybeFuture;
        let info = nusb::list_devices()
            .wait()
            .map_err(|e| fprint_core::Error::Transport(format!("list USB devices: {e}")))?
            .find(|d| d.vendor_id() == id.vid && d.product_id() == id.pid)
            .ok_or_else(|| {
                fprint_core::Error::Transport(format!(
                    "no device {:04x}:{:04x} on the bus",
                    id.vid, id.pid
                ))
            })?;
        let serial = info.serial_number().map(str::to_owned);
        let device = info.open().wait().map_err(|e| {
            fprint_core::Error::Transport(format!("open {:04x}:{:04x}: {e}", id.vid, id.pid))
        })?;
        // Active config may already be 1 after enumeration; failure here is non-fatal.
        let _ = device.set_configuration(1).wait();
        let iface = device
            .detach_and_claim_interface(0)
            .wait()
            .map_err(|e| fprint_core::Error::Transport(format!("claim interface 0: {e}")))?;
        Ok(NusbTransport { iface, serial })
    }
}

/// Force a USB bus reset of the first device matching `id`, then wait for re-enumeration.
///
/// Stronger than sysfs `authorized` toggling: the kernel sends a USB RESET, which reboots the
/// BMKT microcontroller. Existing [`NusbTransport`] handles become invalid — callers must drop
/// them first. Returns `true` when a matching device was reset and reappeared.
///
/// # Errors
/// Failures are logged via the returned `false`; this is best-effort recovery.
#[cfg(feature = "usb")]
#[must_use]
pub fn reset_usb_device(id: super::UsbId) -> bool {
    use nusb::MaybeFuture;
    use std::thread;
    use std::time::{Duration, Instant};

    let info = match nusb::list_devices().wait() {
        Ok(mut iter) => iter.find(|d| d.vendor_id() == id.vid && d.product_id() == id.pid),
        Err(_) => return false,
    };
    let Some(info) = info else {
        return false;
    };
    let device = match info.open().wait() {
        Ok(d) => d,
        Err(_) => return false,
    };
    if device.reset().wait().is_err() {
        return false;
    }
    // Device handle is dead after reset; wait for the node to reappear on the bus.
    drop(device);
    let deadline = Instant::now() + Duration::from_millis(800);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(40));
        let Ok(mut iter) = nusb::list_devices().wait() else {
            continue;
        };
        if iter.any(|d| d.vendor_id() == id.vid && d.product_id() == id.pid) {
            return true;
        }
    }
    false
}

#[cfg(feature = "usb")]
impl UsbTransport for NusbTransport {
    async fn bulk_out(&mut self, ep: u8, data: &[u8]) -> Result<()> {
        // HW-verified: required. Use bounded blocking transfer to avoid unbounded async waits on
        // hardware that goes silent mid-command.
        use nusb::transfer::{Buffer, Bulk, Out};
        let mut endpoint = self.iface.endpoint::<Bulk, Out>(ep).map_err(|e| {
            fprint_core::Error::Transport(format!("claim bulk-out ep {ep:#04x}: {e}"))
        })?;
        let mut buf = Buffer::new(data.len());
        buf.extend_from_slice(data);
        let completion = endpoint.transfer_blocking(buf, USB_TIMEOUT);
        completion
            .status
            .map_err(|e| fprint_core::Error::Transport(format!("bulk_out ep {ep:#04x}: {e}")))
    }

    async fn bulk_in(&mut self, ep: u8, len: usize) -> Result<Vec<u8>> {
        // HW-verified: confirmed — request length must be a multiple of wMaxPacketSize (64 on
        // 06cb:0123 bulk IN) or Linux returns EINVAL.
        use nusb::transfer::{Buffer, Bulk, In};
        let mut endpoint = self.iface.endpoint::<Bulk, In>(ep).map_err(|e| {
            fprint_core::Error::Transport(format!("claim bulk-in ep {ep:#04x}: {e}"))
        })?;
        let packet = endpoint.max_packet_size();
        let req = round_up_packet(len, packet);
        let completion = endpoint.transfer_blocking(Buffer::new(req), USB_TIMEOUT);
        completion
            .status
            .map_err(|e| fprint_core::Error::Transport(format!("bulk_in ep {ep:#04x}: {e}")))?;
        let n = completion.actual_len.min(len);
        Ok(completion.buffer[..n].to_vec())
    }

    async fn interrupt_in(&mut self, ep: u8, len: usize) -> Result<Vec<u8>> {
        // HW-verified: confirmed on Synaptics 06cb:0123 (interrupt IN ep 0x83, wMaxPacketSize 8).
        use nusb::transfer::{Buffer, In, Interrupt, TransferError};
        let mut endpoint = self.iface.endpoint::<Interrupt, In>(ep).map_err(|e| {
            fprint_core::Error::Transport(format!("claim interrupt-in ep {ep:#04x}: {e}"))
        })?;
        let packet = endpoint.max_packet_size();
        let req = round_up_packet(len.max(1), packet);
        let completion = endpoint.transfer_blocking(Buffer::new(req), USB_TIMEOUT);
        match completion.status {
            // Idle wait: nusb reports timeout as Cancelled. Enroll/verify loops poll until
            // their own deadline — treat empty as "no async message yet", not disconnect.
            Err(TransferError::Cancelled) => Ok(Vec::new()),
            Err(e) => Err(fprint_core::Error::Transport(format!(
                "interrupt_in ep {ep:#04x}: {e}"
            ))),
            Ok(()) => {
                let n = completion.actual_len.min(len);
                Ok(completion.buffer[..n].to_vec())
            }
        }
    }

    async fn control(
        &mut self,
        request_type: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &[u8],
    ) -> Result<Vec<u8>> {
        use nusb::transfer::{ControlIn, ControlOut};

        // HW-verified: required. Decode the raw bmRequestType into nusb's typed fields, then issue
        // an IN or OUT control transfer per its direction bit.
        let control_type = decode_control_type(request_type);
        let recipient = decode_recipient(request_type);

        if request_type & 0x80 != 0 {
            // Device-to-host: `data.len()` is the number of bytes to read.
            let length = u16::try_from(data.len()).map_err(|_| {
                fprint_core::Error::Transport("control IN length exceeds u16".to_string())
            })?;
            self.iface
                .control_in(
                    ControlIn {
                        control_type,
                        recipient,
                        request,
                        value,
                        index,
                        length,
                    },
                    USB_TIMEOUT,
                )
                .await
                .map_err(|e| {
                    fprint_core::Error::Transport(format!("control_in req {request:#04x}: {e}"))
                })
        } else {
            self.iface
                .control_out(
                    ControlOut {
                        control_type,
                        recipient,
                        request,
                        value,
                        index,
                        data,
                    },
                    USB_TIMEOUT,
                )
                .await
                .map(|()| Vec::new())
                .map_err(|e| {
                    fprint_core::Error::Transport(format!("control_out req {request:#04x}: {e}"))
                })
        }
    }
}

/// Decode the type field (bits 6..5) of a USB `bmRequestType` byte.
#[cfg(feature = "usb")]
fn decode_control_type(request_type: u8) -> nusb::transfer::ControlType {
    use nusb::transfer::ControlType;
    match (request_type >> 5) & 0b11 {
        0 => ControlType::Standard,
        1 => ControlType::Class,
        _ => ControlType::Vendor, // 2 = Vendor; 3 (Reserved) has no nusb variant, fold to Vendor.
    }
}

/// Decode the recipient field (bits 4..0) of a USB `bmRequestType` byte.
#[cfg(feature = "usb")]
fn decode_recipient(request_type: u8) -> nusb::transfer::Recipient {
    use nusb::transfer::Recipient;
    match request_type & 0b1_1111 {
        0 => Recipient::Device,
        1 => Recipient::Interface,
        2 => Recipient::Endpoint,
        _ => Recipient::Other,
    }
}
