// SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! [`CompositeBackend`] / [`CompositeDevice`]: the heterogeneity seam.
//!
//! One [`fprint_core::Backend`] whose devices come from either the pure-Rust native backend or
//! (with the `shim` feature) the Linux libfprint shim and optional Synaptics BMKT coexistence.
//! The [`Device`] impl on [`CompositeDevice`] delegates every method with an explicit `match`;
//! see the crate docs for why, rather than `enum_dispatch`.

use fprint_core::{
    Backend, Device, DeviceId, DeviceInfo, EnrollProgress, FingerStatus, IdentifyOutcome, Print,
    Result, Temperature, VerifyOutcome,
};

use fprint_backend_native::{VirtualBackend, VirtualDevice};

#[cfg(all(target_os = "linux", feature = "shim"))]
use fprint_backend_libfprint::{LibfprintBackend, LibfprintDevice};

#[cfg(all(target_os = "linux", feature = "shim"))]
use fprint_backend_native::{NusbTransport, SynapticsBackend, SynapticsDevice};

/// A device served by one of the composed backends.
///
/// Without the `shim` feature a `CompositeDevice` is always [`Native`](Self::Native) (used by
/// tests). With `shim` on Linux, [`Synaptics`](Self::Synaptics) and [`Shim`](Self::Shim) are
/// also available for coexistence. `has_feature` is *not* delegated: it inherits
/// [`Device`]'s default via [`Device::info`].
pub enum CompositeDevice {
    /// A device from the pure-Rust virtual/host-image backend.
    Native(VirtualDevice),
    /// Machine-local Synaptics BMKT (`06cb:0123`) when preferring native over the shim.
    #[cfg(all(target_os = "linux", feature = "shim"))]
    Synaptics(SynapticsDevice<NusbTransport>),
    /// A device from the libfprint shim.
    #[cfg(all(target_os = "linux", feature = "shim"))]
    Shim(LibfprintDevice),
}

impl Device for CompositeDevice {
    fn info(&self) -> &DeviceInfo {
        match self {
            CompositeDevice::Native(d) => d.info(),
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.info(),
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.info(),
        }
    }

    fn temperature(&self) -> Option<Temperature> {
        match self {
            CompositeDevice::Native(d) => d.temperature(),
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.temperature(),
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.temperature(),
        }
    }

    async fn open(&mut self) -> Result<()> {
        match self {
            CompositeDevice::Native(d) => d.open().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.open().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.open().await,
        }
    }

    async fn close(&mut self) -> Result<()> {
        match self {
            CompositeDevice::Native(d) => d.close().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.close().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.close().await,
        }
    }

    async fn enroll<F: FnMut(EnrollProgress)>(
        &mut self,
        print: Print,
        on_progress: F,
    ) -> Result<Print> {
        match self {
            CompositeDevice::Native(d) => d.enroll(print, on_progress).await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.enroll(print, on_progress).await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.enroll(print, on_progress).await,
        }
    }

    async fn verify_with_status<F: FnMut(FingerStatus)>(
        &mut self,
        enrolled: &Print,
        on_status: F,
    ) -> Result<VerifyOutcome> {
        match self {
            CompositeDevice::Native(d) => d.verify_with_status(enrolled, on_status).await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.verify_with_status(enrolled, on_status).await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.verify_with_status(enrolled, on_status).await,
        }
    }

    async fn identify_with_status<F: FnMut(FingerStatus)>(
        &mut self,
        gallery: &[Print],
        on_status: F,
    ) -> Result<IdentifyOutcome> {
        match self {
            CompositeDevice::Native(d) => d.identify_with_status(gallery, on_status).await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.identify_with_status(gallery, on_status).await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.identify_with_status(gallery, on_status).await,
        }
    }

    async fn list_prints(&mut self) -> Result<Vec<Print>> {
        match self {
            CompositeDevice::Native(d) => d.list_prints().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.list_prints().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.list_prints().await,
        }
    }

    async fn delete_print(&mut self, print: &Print) -> Result<()> {
        match self {
            CompositeDevice::Native(d) => d.delete_print(print).await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.delete_print(print).await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.delete_print(print).await,
        }
    }

    async fn clear_storage(&mut self) -> Result<()> {
        match self {
            CompositeDevice::Native(d) => d.clear_storage().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.clear_storage().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.clear_storage().await,
        }
    }

    async fn suspend(&mut self) -> Result<()> {
        match self {
            CompositeDevice::Native(d) => d.suspend().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.suspend().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.suspend().await,
        }
    }

    async fn resume(&mut self) -> Result<()> {
        match self {
            CompositeDevice::Native(d) => d.resume().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Synaptics(d) => d.resume().await,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            CompositeDevice::Shim(d) => d.resume().await,
        }
    }
}

/// A [`Backend`] composing the native virtual backend with (Linux + `shim`) libfprint and
/// optional Synaptics BMKT coexistence.
///
/// Package-A / native-only daemons do **not** use this type — they construct
/// [`fprint_backend_native::SynapticsBackend`] directly. This seam is for tests
/// ([`with_native`](Self::with_native)) and for shim-enabled binaries that prefer native
/// BMKT for `06cb:0123` via [`with_shim_prefer_synaptics`](Self::with_shim_prefer_synaptics).
pub struct CompositeBackend {
    native: VirtualBackend,
    #[cfg(all(target_os = "linux", feature = "shim"))]
    shim: Option<LibfprintBackend>,
    /// Prefer [`SynapticsBackend`] for `06cb:0123` before the shim.
    #[cfg(all(target_os = "linux", feature = "shim"))]
    prefer_synaptics: bool,
}

impl CompositeBackend {
    /// Compose the native backend with the libfprint shim (Linux + `shim` feature).
    #[cfg(all(target_os = "linux", feature = "shim"))]
    pub fn new(native: VirtualBackend, shim: LibfprintBackend) -> Self {
        CompositeBackend {
            native,
            shim: Some(shim),
            prefer_synaptics: false,
        }
    }

    /// Shim-backed production composite that serves `06cb:0123` via native BMKT when present.
    ///
    /// Other readers stay on the libfprint shim. Enable from the daemon with
    /// `FPRINT_NATIVE_SYNAPTICS=1`.
    #[cfg(all(target_os = "linux", feature = "shim"))]
    pub fn with_shim_prefer_synaptics(shim: LibfprintBackend) -> Self {
        CompositeBackend {
            native: VirtualBackend::new(Vec::new()),
            shim: Some(shim),
            prefer_synaptics: true,
        }
    }

    /// A native-only composite (virtual/host-image). Available on every host; used by tests.
    pub fn with_native(native: VirtualBackend) -> Self {
        CompositeBackend {
            native,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            shim: None,
            #[cfg(all(target_os = "linux", feature = "shim"))]
            prefer_synaptics: false,
        }
    }
}

impl Backend for CompositeBackend {
    type Device = CompositeDevice;

    async fn enumerate(&self) -> Result<Vec<CompositeDevice>> {
        let mut out: Vec<CompositeDevice> = Vec::new();

        #[cfg(all(target_os = "linux", feature = "shim"))]
        if self.prefer_synaptics {
            match SynapticsBackend::new().enumerate().await {
                Ok(devs) => {
                    if devs.is_empty() {
                        eprintln!(
                            "synaptics native: 06cb:0123 not claimed at enumerate (busy?); shim may take over"
                        );
                    }
                    out.extend(devs.into_iter().map(CompositeDevice::Synaptics));
                }
                Err(e) => {
                    eprintln!(
                        "synaptics native: enumerate failed ({e}); falling through to shim if present"
                    );
                }
            }
        }

        let native = self
            .native
            .enumerate()
            .await?
            .into_iter()
            .map(CompositeDevice::Native);
        out.extend(native);

        #[cfg(all(target_os = "linux", feature = "shim"))]
        match &self.shim {
            Some(shim) => {
                let claimed_synaptics = out
                    .iter()
                    .any(|d| matches!(d, CompositeDevice::Synaptics(_)));
                let shim_devs = shim.enumerate().await?;
                for d in shim_devs {
                    if claimed_synaptics && d.info().driver.as_str() == "synaptics" {
                        // Native already owns 06cb:0123; do not publish a second D-Bus device.
                        continue;
                    }
                    out.push(CompositeDevice::Shim(d));
                }
            }
            None => {}
        }

        Ok(out)
    }

    async fn open(&self, id: &DeviceId) -> Result<CompositeDevice> {
        #[cfg(all(target_os = "linux", feature = "shim"))]
        if self.prefer_synaptics && SynapticsBackend::owns_id(id) {
            match SynapticsBackend::new().open(id).await {
                Ok(d) => return Ok(CompositeDevice::Synaptics(d)),
                // Mirror enumerate: if native cannot claim, fall through to the shim when present.
                Err(e) => {
                    eprintln!("synaptics native: open failed ({e}); falling through to shim if present");
                }
            }
        }

        match self.native.open(id).await {
            Ok(d) => Ok(CompositeDevice::Native(d)),
            #[cfg(all(target_os = "linux", feature = "shim"))]
            Err(fprint_core::Error::NotFound) => match &self.shim {
                Some(shim) => shim.open(id).await.map(CompositeDevice::Shim),
                None => Err(fprint_core::Error::NotFound),
            },
            #[cfg(not(all(target_os = "linux", feature = "shim")))]
            Err(fprint_core::Error::NotFound) => Err(fprint_core::Error::NotFound),
            Err(e) => Err(e),
        }
    }
}
