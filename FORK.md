# fprintd-rs (fork notes)

Fork of [P4suta/fprintd](https://github.com/P4suta/fprintd) for AerynOS / COSMIC:

- Keep C **libfprint** as the driver shim for the general matrix; this fork also has a **machine-local** native MoC path for Synaptics `06cb:0123` (`fprint-backend-native::moc::synaptics`) — BMKT from usbmon (`scripts/capture-bmkt-0123.sh`), not an LGPL port.
  - `FPRINT_NATIVE_SYNAPTICS=1` — native-first for `06cb:0123`, shim for other readers (`scripts/dogfood-native-synaptics.sh`).
  - `FPRINT_NATIVE_ONLY=1` / `NATIVE_ONLY=1` dogfood — package A: no shim (this machine’s only reader).
  - Ops: verify `0x65`, enroll `0x51`, delete `0x81`; greeter `"any"` = sequential `VERIFY_USER` (seed `0xe1`/`0xe3` disabled — returns `0x63` and burns verify on this unit). Host list from the store (`STORAGE_LIST` off).
  - Sleep recover: SessionFin on suspend; resume settle + warm (no proactive reauth); bring_up waits for FW ≥10.x; Open escalates soft → one USB bus reset → last-resort `authorized`. Manual: `scripts/reset-fingerprint-reader.sh`.
- Add a **Rust `pam_fprintd.so`** (`crates/pam-fprintd`) instead of depending on C `fprintd-pam`.
- Ship D-Bus / PolicyKit / systemd bits under `contrib/`.
- Integrate with COSMIC: enroll UI in cosmic-settings; login + lock via PAM service `cosmic-greeter` (greetd + in-session greeter). Greeter fork is at `../cosmic-greeter` if UX work is needed.

## Build (local moss extract, no root)

```bash
# one-time: fetch + extract deps into .deps/sysroot (see scripts/fetch-deps.sh)
./scripts/dev-build.sh
```

Produces:

- `target/debug/fprintd` — daemon (install as `/usr/libexec/fprintd-rs`)
- `target/debug/libpam_fprintd.so` — PAM module (install as `pam_fprintd.so`)
- `target/debug/fprintd-{enroll,list,verify,delete}` — stock-compatible CLI helpers

## System install (needs root)

```bash
sudo moss pkg add -y \
  name\(libfprint\) name\(libfprint-devel\) \
  name\(glib2-devel\) name\(linux-pam-devel\)
# Optional oracle / policy source:
# sudo moss pkg add -y name\(fprintd\) name\(fprintd-pam\)

sudo ./scripts/install-system.sh
```

Then enroll and install the full stack (daemon + parallel login/lock UI):

```bash
fprintd-enroll   # or cosmic-settings Users → under Password
./scripts/install-all.sh
```

PAM admits a short-lived ticket after a D-Bus verify match. The stock
`fprintd` package may stay for CLI helpers; `fprintd-rs` shadows the C daemon
via `Alias=fprintd.service`.
