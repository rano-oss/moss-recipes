// SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Match-on-chip (MoC) native drivers.
//!
//! Host-image sensors plug into [`crate::FrameSource`]; MoC sensors do not stream pixels. They
//! speak a command protocol, keep templates on the chip, and implement [`fprint_core::Device`]
//! directly. This module is the home for those drivers.
//!
//! Today: Synaptics BMKT for the machine-local `06cb:0123` unit. See [`synaptics`].

pub mod synaptics;

pub use synaptics::{BmktOp, BmktRequest, BmktResponse, SynapticsDevice, SynapticsIds};
#[cfg(feature = "usb")]
pub use synaptics::SynapticsBackend;
