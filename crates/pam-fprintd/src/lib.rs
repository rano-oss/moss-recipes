// SPDX-FileCopyrightText: 2026 fprintd-rs contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! PAM module speaking the fprintd D-Bus contract (`net.reactivated.Fprint`).
//!
//! Drop-in behaviour for stock `pam_fprintd.so`: Claim → VerifyStart("any") →
//! VerifyStatus, with `max-tries=` / `timeout=` / `debug` module arguments.
//!
//! While verifying, the TTY password prompt stays open in parallel: typed
//! characters are a hidden password. On Enter the module sets `PAM_AUTHTOK` and
//! returns `PAM_AUTHINFO_UNAVAIL` so `pam_unix try_first_pass` can finish auth.
//! Fingerprint match still returns `PAM_SUCCESS` immediately.
//!
//! Honours Settings `com.system76.CosmicFprint` `login_enabled` (same as greeter).

#![cfg(target_os = "linux")]

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::time::Duration;

use futures_util::StreamExt;
use pam::constants::{PamFlag, PamResultCode};
use pam::conv::Conv;
use pam::items::{AuthTok, Item};
use pam::module::{PamHandle, PamHooks};
use pam::pam_hooks;
use tokio::io::unix::AsyncFd;
use zbus::proxy;
use zbus::{Connection, OwnedObjectPath};

const BUS_NAME: &str = "net.reactivated.Fprint";
const FPRINT_CONFIG_APP: &str = "com.system76.CosmicFprint";

const DEFAULT_MAX_TRIES: u32 = 3;
const DEFAULT_TIMEOUT_SECS: u64 = 30;
const MIN_TIMEOUT_SECS: u64 = 1;
const MAX_PASSWORD_BYTES: usize = 512;

struct PamFprintd;

pam_hooks!(PamFprintd);

#[derive(Clone, Copy)]
struct Options {
    debug: bool,
    max_tries: u32,
    timeout_secs: u64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            debug: false,
            max_tries: DEFAULT_MAX_TRIES,
            timeout_secs: DEFAULT_TIMEOUT_SECS,
        }
    }
}

impl Options {
    fn from_args(args: &[&CStr]) -> Self {
        let mut opts = Self::default();
        for arg in args {
            let Ok(s) = arg.to_str() else { continue };
            if s == "debug" || s == "debug=on" || s == "debug=true" || s == "debug=1" {
                opts.debug = true;
            } else if let Some(v) = s.strip_prefix("max-tries=") {
                if let Ok(n) = v.parse::<i64>() {
                    opts.max_tries = if n < 0 {
                        u32::MAX
                    } else if n < 1 {
                        DEFAULT_MAX_TRIES
                    } else {
                        n as u32
                    };
                }
            } else if let Some(v) = s.strip_prefix("timeout=") {
                if let Ok(n) = v.parse::<i64>() {
                    let secs = if n < 0 { u64::MAX } else { n as u64 };
                    opts.timeout_secs = secs.max(MIN_TIMEOUT_SECS);
                }
            }
        }
        opts
    }
}

#[derive(Debug)]
enum Outcome {
    Match,
    /// User typed a password; caller should set PAM_AUTHTOK and continue the stack.
    Password(String),
    Unavailable,
    AuthErr,
    MaxTries,
}

#[proxy(
    default_service = "net.reactivated.Fprint",
    interface = "net.reactivated.Fprint.Manager",
    default_path = "/net/reactivated/Fprint/Manager"
)]
trait FprintManager {
    #[zbus(name = "GetDevices")]
    fn get_devices(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
}

#[proxy(
    default_service = "net.reactivated.Fprint",
    interface = "net.reactivated.Fprint.Device"
)]
trait FprintDevice {
    fn claim(&self, username: &str) -> zbus::Result<()>;
    fn release(&self) -> zbus::Result<()>;
    #[zbus(name = "ListEnrolledFingers")]
    fn list_enrolled_fingers(&self, username: &str) -> zbus::Result<Vec<String>>;
    #[zbus(name = "VerifyStart")]
    fn verify_start(&self, finger_name: &str) -> zbus::Result<()>;
    #[zbus(name = "VerifyStop")]
    fn verify_stop(&self) -> zbus::Result<()>;

    #[zbus(property, name = "scan-type")]
    fn scan_type(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn name(&self) -> zbus::Result<String>;

    #[zbus(signal, name = "VerifyStatus")]
    fn verify_status(&self, result: String, done: bool) -> zbus::Result<()>;
    #[zbus(signal, name = "VerifyFingerSelected")]
    fn verify_finger_selected(&self, finger_name: String) -> zbus::Result<()>;
}

impl PamHooks for PamFprintd {
    fn sm_authenticate(pamh: &mut PamHandle, args: Vec<&CStr>, _flags: PamFlag) -> PamResultCode {
        let opts = Options::from_args(&args);
        if is_remote(pamh) {
            return PamResultCode::PAM_AUTHINFO_UNAVAIL;
        }

        let username = match pamh.get_user(None) {
            Ok(u) => u,
            Err(e) => {
                log_err(pamh, opts.debug, &format!("get_user failed: {e:?}"));
                return PamResultCode::PAM_AUTHINFO_UNAVAIL;
            }
        };

        if !login_enabled_for_user(&username) {
            log_dbg(
                pamh,
                opts.debug,
                "fingerprint disabled in CosmicFprint settings",
            );
            return PamResultCode::PAM_AUTHINFO_UNAVAIL;
        }

        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                log_err(pamh, opts.debug, &format!("tokio runtime: {e}"));
                return PamResultCode::PAM_SYSTEM_ERR;
            }
        };

        match rt.block_on(authenticate(pamh, &username, opts)) {
            Ok(Outcome::Match) => PamResultCode::PAM_SUCCESS,
            Ok(Outcome::Password(password)) => {
                if let Err(code) = set_authtok(pamh, &password) {
                    return code;
                }
                // Continue to pam_unix try_first_pass with the typed password.
                PamResultCode::PAM_AUTHINFO_UNAVAIL
            }
            Ok(Outcome::Unavailable) => PamResultCode::PAM_AUTHINFO_UNAVAIL,
            Ok(Outcome::AuthErr) => PamResultCode::PAM_AUTH_ERR,
            Ok(Outcome::MaxTries) => PamResultCode::PAM_MAXTRIES,
            Err(e) => {
                log_err(pamh, opts.debug, &format!("auth error: {e}"));
                PamResultCode::PAM_AUTHINFO_UNAVAIL
            }
        }
    }

    fn sm_setcred(_pamh: &mut PamHandle, _args: Vec<&CStr>, _flags: PamFlag) -> PamResultCode {
        PamResultCode::PAM_SUCCESS
    }
}

fn set_authtok(pamh: &mut PamHandle, password: &str) -> Result<(), PamResultCode> {
    let c = CString::new(password).map_err(|_| PamResultCode::PAM_BUF_ERR)?;
    let item = unsafe { AuthTok::from_raw(c.as_ptr()) };
    pamh.set_item_str(item).map_err(|code| code)
}

fn is_remote(pamh: &PamHandle) -> bool {
    match pamh.get_item::<pam::items::RHost>() {
        Ok(Some(rhost)) => {
            let s = rhost.to_string_lossy();
            !s.is_empty() && s != "localhost"
        }
        Ok(None) | Err(_) => false,
    }
}

/// Settings toggle `com.system76.CosmicFprint` / `login_enabled` (default true).
fn login_enabled_for_user(username: &str) -> bool {
    let Some(home) = user_home(username) else {
        return true;
    };
    let path = home
        .join(".config/cosmic")
        .join(FPRINT_CONFIG_APP)
        .join("v1/login_enabled");
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return true;
    };
    match raw.trim() {
        "false" | "False" | "0" | "no" | "off" => false,
        _ => true,
    }
}

fn user_home(username: &str) -> Option<PathBuf> {
    let c_name = CString::new(username).ok()?;
    unsafe {
        let pwd = libc::getpwnam(c_name.as_ptr());
        if pwd.is_null() {
            return None;
        }
        let dir = (*pwd).pw_dir;
        if dir.is_null() {
            return None;
        }
        let home = CStr::from_ptr(dir).to_string_lossy().into_owned();
        Some(PathBuf::from(home))
    }
}

async fn authenticate(
    pamh: &PamHandle,
    username: &str,
    opts: Options,
) -> Result<Outcome, String> {
    let conn = Connection::system()
        .await
        .map_err(|e| format!("system bus: {e}"))?;

    let manager = FprintManagerProxy::new(&conn)
        .await
        .map_err(|e| format!("manager proxy: {e}"))?;

    let devices = manager
        .get_devices()
        .await
        .map_err(|e| format!("GetDevices: {e}"))?;

    if devices.is_empty() {
        log_dbg(pamh, opts.debug, "no fingerprint devices");
        return Ok(Outcome::Unavailable);
    }

    let mut best: Option<(OwnedObjectPath, usize)> = None;
    for path in &devices {
        let n = enrolled_count(&conn, path, username).await.unwrap_or(0);
        log_dbg(
            pamh,
            opts.debug,
            &format!("{path} enrolled prints for {username}: {n}"),
        );
        match &best {
            Some((_, cur)) if n <= *cur => {}
            _ => best = Some((path.clone(), n)),
        }
    }

    let (device_path, enrolled) = best.ok_or_else(|| "no device".to_string())?;
    if enrolled == 0 {
        log_dbg(pamh, opts.debug, "no enrolled prints on selected device");
        return Ok(Outcome::Unavailable);
    }

    let multi = devices.len() > 1;
    let device = FprintDeviceProxy::builder(&conn)
        .path(&device_path)
        .build()
        .await
        .map_err(|e| format!("device proxy: {e}"))?;

    device
        .claim(username)
        .await
        .map_err(|e| format!("Claim: {e}"))?;

    // Stock pam_fprintd: on success, skip Release and drop the bus so the daemon
    // tears the claim down via NameOwnerChanged. On failure, Release explicitly.
    let result = verify_loop(pamh, &conn, &device, multi, opts).await;

    if !matches!(result, Ok(Outcome::Match)) {
        let _ = device.release().await;
    }

    result
}

async fn enrolled_count(
    conn: &Connection,
    path: &OwnedObjectPath,
    username: &str,
) -> Result<usize, String> {
    let device = FprintDeviceProxy::builder(conn)
        .path(path)
        .build()
        .await
        .map_err(|e| format!("device proxy: {e}"))?;
    let fingers = device
        .list_enrolled_fingers(username)
        .await
        .map_err(|e| format!("ListEnrolledFingers: {e}"))?;
    Ok(fingers.len())
}

async fn verify_loop(
    pamh: &PamHandle,
    conn: &Connection,
    device: &FprintDeviceProxy<'_>,
    multi: bool,
    opts: Options,
) -> Result<Outcome, String> {
    let scan_type = device.scan_type().await.unwrap_or_else(|_| "press".into());
    let is_swipe = scan_type == "swipe";
    let driver = if multi {
        device.name().await.ok()
    } else {
        None
    };

    let dbus = zbus::fdo::DBusProxy::new(conn)
        .await
        .map_err(|e| format!("DBus proxy: {e}"))?;
    let mut name_owner = dbus
        .receive_name_owner_changed()
        .await
        .map_err(|e| format!("NameOwnerChanged match: {e}"))?;

    let mut tty = TtyPassword::open().ok();
    if let Some(tty) = tty.as_mut() {
        let _ = tty.write_prompt(&password_prompt_line(is_swipe));
    } else {
        let text = finger_prompt("any", driver.as_deref(), is_swipe);
        let _ = send_info(pamh, &text);
    }

    let mut password = Vec::<u8>::new();
    let mut tries_left = opts.max_tries;
    while tries_left > 0 {
        let mut status = device
            .receive_verify_status()
            .await
            .map_err(|e| format!("match VerifyStatus: {e}"))?;
        let mut finger_sel = device
            .receive_verify_finger_selected()
            .await
            .map_err(|e| format!("match VerifyFingerSelected: {e}"))?;

        if let Err(e) = device.verify_start("any").await {
            let msg = e.to_string();
            if msg.contains("NoEnrolledPrints") {
                return Ok(Outcome::Unavailable);
            }
            return Err(format!("VerifyStart: {e}"));
        }

        let timeout = Duration::from_secs(opts.timeout_secs);
        let outcome: Result<VerifyRound, tokio::time::error::Elapsed> =
            tokio::time::timeout(timeout, async {
                loop {
                    tokio::select! {
                        Some(sig) = name_owner.next() => {
                            if let Ok(args) = sig.args() {
                                if args.name() == BUS_NAME {
                                    log_err(
                                        pamh,
                                        opts.debug,
                                        "fprintd name owner changed during verify",
                                    );
                                    return VerifyRound::Disconnected;
                                }
                            }
                        }
                        Some(sig) = finger_sel.next() => {
                            if let Ok(args) = sig.args() {
                                if tty.is_none() {
                                    let text = finger_prompt(
                                        &args.finger_name,
                                        driver.as_deref(),
                                        is_swipe,
                                    );
                                    let _ = send_info(pamh, &text);
                                }
                            }
                        }
                        Some(sig) = status.next() => {
                            if let Ok(args) = sig.args() {
                                log_dbg(
                                    pamh,
                                    opts.debug,
                                    &format!(
                                        "VerifyStatus: {} done={}",
                                        args.result, args.done
                                    ),
                                );
                                if args.done {
                                    return VerifyRound::Status(args.result.clone());
                                }
                                if tty.is_none() {
                                    if let Some(retry_msg) =
                                        verify_retry_message(&args.result, is_swipe)
                                    {
                                        let _ = send_err(pamh, retry_msg);
                                    }
                                }
                            }
                        }
                        ready = wait_tty_byte(tty.as_ref()), if tty.is_some() => {
                            match ready {
                                TtyEvent::Byte(b) => {
                                    match handle_password_byte(&mut password, b) {
                                        PasswordEdit::Continue => {}
                                        PasswordEdit::Submit => {
                                            let pw = String::from_utf8_lossy(&password)
                                                .into_owned();
                                            return VerifyRound::Password(pw);
                                        }
                                        PasswordEdit::Cancel => {
                                            return VerifyRound::Cancel;
                                        }
                                    }
                                }
                                TtyEvent::Eof | TtyEvent::Error => {
                                    return VerifyRound::Cancel;
                                }
                            }
                        }
                        else => {
                            return VerifyRound::Disconnected;
                        }
                    }
                }
            })
            .await;

        let _ = device.verify_stop().await;

        let round = match outcome {
            Ok(r) => r,
            Err(_) => {
                if let Some(tty) = tty.as_mut() {
                    let _ = tty.write_prompt("\r\nVerification timed out\r\n");
                } else {
                    let _ = send_info(pamh, "Verification timed out");
                }
                return Ok(Outcome::Unavailable);
            }
        };

        match round {
            VerifyRound::Status(result) => match result.as_str() {
                "verify-match" => {
                    if let Some(tty) = tty.as_mut() {
                        let _ = tty.write_prompt("\r\n");
                    }
                    return Ok(Outcome::Match);
                }
                "verify-no-match" => {
                    if let Some(tty) = tty.as_mut() {
                        let _ = tty.write_prompt(
                            "\r\nFailed to match fingerprint — try again or type password\r\n",
                        );
                        let _ = tty.write_prompt(&password_prompt_line(is_swipe));
                    } else {
                        let _ = send_err(pamh, "Failed to match fingerprint");
                    }
                    password.clear();
                    tries_left = tries_left.saturating_sub(1);
                }
                "verify-unknown-error" | "verify-disconnected" => {
                    return Ok(Outcome::Unavailable);
                }
                other => {
                    log_err(pamh, opts.debug, &format!("unexpected verify result: {other}"));
                    let _ = send_err(pamh, "An unknown error occurred");
                    return Ok(Outcome::AuthErr);
                }
            },
            VerifyRound::Password(pw) => {
                if let Some(tty) = tty.as_mut() {
                    let _ = tty.write_prompt("\r\n");
                }
                if pw.is_empty() {
                    // Bare Enter → fall through to pam_unix prompt without a token.
                    return Ok(Outcome::Unavailable);
                }
                return Ok(Outcome::Password(pw));
            }
            VerifyRound::Cancel => {
                if let Some(tty) = tty.as_mut() {
                    let _ = tty.write_prompt("\r\n");
                }
                return Ok(Outcome::Unavailable);
            }
            VerifyRound::Disconnected => return Ok(Outcome::Unavailable),
        }
    }

    Ok(Outcome::MaxTries)
}

enum VerifyRound {
    Status(String),
    Password(String),
    Cancel,
    Disconnected,
}

enum TtyEvent {
    Byte(u8),
    Eof,
    Error,
}

enum PasswordEdit {
    Continue,
    Submit,
    Cancel,
}

fn handle_password_byte(buf: &mut Vec<u8>, b: u8) -> PasswordEdit {
    match b {
        b'\n' | b'\r' => PasswordEdit::Submit,
        0x03 | 0x04 => PasswordEdit::Cancel, // Ctrl-C / Ctrl-D
        0x7f | 0x08 => {
            let _ = buf.pop();
            PasswordEdit::Continue
        }
        // Ignore other controls.
        c if c < 0x20 => PasswordEdit::Continue,
        c => {
            if buf.len() < MAX_PASSWORD_BYTES {
                buf.push(c);
            }
            PasswordEdit::Continue
        }
    }
}

fn password_prompt_line(swipe: bool) -> String {
    if swipe {
        "Password (or swipe fingerprint): ".into()
    } else {
        "Password (or place finger): ".into()
    }
}

struct TtyPassword {
    async_fd: AsyncFd<OwnedFd>,
    orig: libc::termios,
}

impl TtyPassword {
    fn open() -> std::io::Result<Self> {
        let file = File::options().read(true).write(true).open("/dev/tty")?;
        let fd = OwnedFd::from(file);
        let raw = fd.as_raw_fd();

        let flags = unsafe { libc::fcntl(raw, libc::F_GETFL) };
        if flags < 0 {
            return Err(std::io::Error::last_os_error());
        }
        if unsafe { libc::fcntl(raw, libc::F_SETFL, flags | libc::O_NONBLOCK) } != 0 {
            return Err(std::io::Error::last_os_error());
        }

        let mut orig = unsafe { std::mem::zeroed::<libc::termios>() };
        if unsafe { libc::tcgetattr(raw, &mut orig) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut raw_termios = orig;
        raw_termios.c_lflag &= !(libc::ECHO | libc::ECHOE | libc::ECHOK | libc::ECHONL);
        raw_termios.c_lflag &= !(libc::ICANON | libc::ISIG);
        raw_termios.c_cc[libc::VMIN] = 0;
        raw_termios.c_cc[libc::VTIME] = 0;
        if unsafe { libc::tcsetattr(raw, libc::TCSANOW, &raw_termios) } != 0 {
            return Err(std::io::Error::last_os_error());
        }

        // SAFETY: OwnedFd owns a valid fd; we do not replace it while AsyncFd holds it.
        let async_fd = unsafe { AsyncFd::register(fd) }.map_err(std::io::Error::from)?;
        Ok(Self { async_fd, orig })
    }

    fn write_prompt(&mut self, text: &str) -> std::io::Result<()> {
        let raw = self.async_fd.get_ref().as_raw_fd();
        let mut f = unsafe { File::from_raw_fd(raw) };
        let res = f.write_all(text.as_bytes()).and_then(|_| f.flush());
        std::mem::forget(f); // do not close — AsyncFd/OwnedFd owns it
        res
    }
}

impl Drop for TtyPassword {
    fn drop(&mut self) {
        let raw = self.async_fd.get_ref().as_raw_fd();
        unsafe {
            libc::tcsetattr(raw, libc::TCSANOW, &self.orig);
        }
    }
}

async fn wait_tty_byte(tty: Option<&TtyPassword>) -> TtyEvent {
    let Some(tty) = tty else {
        std::future::pending::<()>().await;
        unreachable!()
    };
    loop {
        let mut guard = match tty.async_fd.readable().await {
            Ok(g) => g,
            Err(_) => return TtyEvent::Error,
        };
        let mut buf = [0u8; 1];
        let n = unsafe {
            libc::read(
                tty.async_fd.get_ref().as_raw_fd(),
                buf.as_mut_ptr().cast::<libc::c_void>(),
                1,
            )
        };
        match n {
            1 => {
                guard.retain_ready();
                return TtyEvent::Byte(buf[0]);
            }
            0 => {
                guard.clear_ready();
                return TtyEvent::Eof;
            }
            _ => {
                let err = std::io::Error::last_os_error();
                if err.kind() == ErrorKind::WouldBlock {
                    guard.clear_ready();
                    continue;
                }
                return TtyEvent::Error;
            }
        }
    }
}

fn finger_prompt(finger: &str, driver: Option<&str>, swipe: bool) -> String {
    let action = if swipe { "Swipe" } else { "Place" };
    let prep = if swipe { "across" } else { "on" };
    let finger_name = match finger {
        "any" => "your finger".into(),
        "left-thumb" => "your left thumb".into(),
        "left-index-finger" => "your left index finger".into(),
        "left-middle-finger" => "your left middle finger".into(),
        "left-ring-finger" => "your left ring finger".into(),
        "left-little-finger" => "your left little finger".into(),
        "right-thumb" => "your right thumb".into(),
        "right-index-finger" => "your right index finger".into(),
        "right-middle-finger" => "your right middle finger".into(),
        "right-ring-finger" => "your right ring finger".into(),
        "right-little-finger" => "your right little finger".into(),
        other => format!("your {other}"),
    };
    match driver {
        Some(name) => format!("{action} {finger_name} {prep} {name}"),
        None => format!("{action} {finger_name} {prep} the fingerprint reader"),
    }
}

fn verify_retry_message(result: &str, swipe: bool) -> Option<&'static str> {
    match result {
        "verify-retry-scan" => Some(if swipe {
            "Swipe your finger again"
        } else {
            "Place your finger on the reader again"
        }),
        "verify-swipe-too-short" => Some("Swipe was too short, try again"),
        "verify-finger-not-centered" => Some("Center your finger on the reader and try again"),
        "verify-remove-and-retry" => Some("Remove your finger and try again"),
        "verify-too-fast" => Some(if swipe {
            "Swipe was too fast, try again"
        } else {
            "Finger was removed too quickly, try again"
        }),
        _ => None,
    }
}

fn send_info(pamh: &PamHandle, msg: &str) -> Result<(), PamResultCode> {
    let conv = pamh
        .get_item::<Conv>()
        .map_err(|_| PamResultCode::PAM_CONV_ERR)?;
    let Some(conv) = conv else {
        return Err(PamResultCode::PAM_CONV_ERR);
    };
    conv.send(pam::constants::PAM_TEXT_INFO, msg)
        .map_err(|_| PamResultCode::PAM_CONV_ERR)?;
    Ok(())
}

fn send_err(pamh: &PamHandle, msg: &str) -> Result<(), PamResultCode> {
    let conv = pamh
        .get_item::<Conv>()
        .map_err(|_| PamResultCode::PAM_CONV_ERR)?;
    let Some(conv) = conv else {
        return Err(PamResultCode::PAM_CONV_ERR);
    };
    conv.send(pam::constants::PAM_ERROR_MSG, msg)
        .map_err(|_| PamResultCode::PAM_CONV_ERR)?;
    Ok(())
}

fn log_dbg(_pamh: &PamHandle, debug: bool, msg: &str) {
    if debug {
        syslog(libc::LOG_DEBUG, msg);
    }
}

fn log_err(_pamh: &PamHandle, _debug: bool, msg: &str) {
    syslog(libc::LOG_ERR, msg);
}

fn syslog(priority: libc::c_int, msg: &str) {
    let Ok(cmsg) = CString::new(format!("pam_fprintd: {msg}")) else {
        return;
    };
    unsafe {
        libc::syslog(priority, c"%s".as_ptr(), cmsg.as_ptr());
    }
}
