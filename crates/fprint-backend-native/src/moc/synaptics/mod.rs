// SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Synaptics BMKT match-on-chip driver — **machine-local** for `06cb:0123`.
//!
//! ## Provenance (read before editing)
//!
//! Original code from interoperability facts and live USB observation on one host.
//! **Do not** transliterate libfprint's LGPL `synaptics.c` / `bmkt_*.h`. Protocol opcode
//! values and message layouts stay `HW-verified: required` until filled from a usbmon
//! capture of a working session on this unit (`scripts/capture-bmkt-0123.sh`).
//!
//! Public facts used here (names and architecture only):
//! - Family is Match-on-Chip BMKT over USB bulk + interrupt (libfprint device DB).
//! - Command channel is sequenced request/response on bulk OUT/IN.
//! - Finger events arrive on interrupt IN.
//! - Templates stay on the sensor; host prints are `(finger_id, user_id)` handles.
//!
//! ## This machine (confirmed 2026-11-29)
//!
//! | Fact | Value | Evidence |
//! | --- | --- | --- |
//! | VID:PID | `06cb:0123` | `lsusb` / sysfs |
//! | Speed | Full Speed 12 Mb/s | sysfs `speed` |
//! | Class | Vendor-specific (`ff`) | descriptors |
//! | Bulk OUT | `0x01`, 64 B | sysfs `ep_01` |
//! | Bulk IN | `0x81`, 64 B | sysfs `ep_81` |
//! | Interrupt IN | `0x83`, 8 B, interval 4 | sysfs `ep_83` |
//! | Serial | `9c2341913ca5` | `lsusb -v` |
//! | BMKT frame | `a7 fe seq cmd len …` / `00 00 fe seq cmd …` | usbmon |
//! | Firmware | 10.1 | version blob offset 10 |
//! | Works today | native verify/identify/enroll/delete; shim for list-gallery | usbmon + dogfood |
//!
//! Enroll: `0x51` → progress `0x55`/`0x60` → `0x59`. Delete: `0x81` → `0x83`.
//! On-sensor `list_prints` still needs a gallery dump capture (not in list-verify).

#[cfg(feature = "usb")]
mod backend;
mod device;
mod ids;
mod payload;
mod proto;
mod session;

#[cfg(feature = "usb")]
pub use backend::SynapticsBackend;
pub use device::SynapticsDevice;
pub use ids::SynapticsIds;
pub use proto::{BmktOp, BmktRequest, BmktResponse};
