// Copyright 2026 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parallel fingerprint verify via `net.reactivated.Fprint` for polkit dialogs.
//!
//! On match, a short-lived ticket under `$XDG_RUNTIME_DIR/cosmic-fprint/ok` lets
//! `pam_exec` / `cosmic-fprint-ticket-check` admit the user without a second swipe.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cosmic::iced::{self, Subscription};
use cosmic_config::ConfigGet;
use futures::SinkExt;
use futures_util::StreamExt;
use zbus::proxy;
use zbus::{Connection, OwnedObjectPath};

const BUS_NAME: &str = "net.reactivated.Fprint";
const FPRINT_CONFIG_APP: &str = "com.system76.CosmicFprint";
const FPRINT_CONFIG_VERSION: u64 = 1;

/// Settings toggle shared with greeter (`login_enabled`, default true).
pub fn fingerprint_enabled() -> bool {
    match cosmic_config::Config::new(FPRINT_CONFIG_APP, FPRINT_CONFIG_VERSION) {
        Ok(helper) => helper.get::<bool>("login_enabled").unwrap_or(true),
        Err(_) => true,
    }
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

    #[zbus(signal, name = "VerifyStatus")]
    fn verify_status(&self, result: String, done: bool) -> zbus::Result<()>;
    #[zbus(signal, name = "VerifyFingerSelected")]
    fn verify_finger_selected(&self, finger_name: String) -> zbus::Result<()>;
}

#[derive(Debug, Clone)]
pub enum Event {
    Status(String),
    Matched,
    Unavailable(String),
    Failed(String),
}

fn ticket_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Session ticket under the user's runtime dir (same path as lock-screen).
pub fn write_session_ticket() -> std::io::Result<()> {
    let dir = dirs::runtime_dir()
        .ok_or_else(|| std::io::Error::other("no XDG_RUNTIME_DIR"))?
        .join("cosmic-fprint");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("ok"), format!("{}\n", ticket_timestamp()))
}

pub fn clear_session_ticket() {
    if let Some(runtime) = dirs::runtime_dir() {
        let _ = std::fs::remove_file(runtime.join("cosmic-fprint/ok"));
    }
}

/// Aborts a Tokio task when dropped — iced stream abort also cancels verify.
pub struct AbortOnDrop(pub tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub fn subscription(username: &str) -> Subscription<Event> {
    let username = username.to_owned();
    Subscription::run_with(username.clone(), move |username| {
        let username = username.clone();
        iced::stream::channel(16, async move |mut output| {
            let (tx, mut rx) = tokio::sync::mpsc::channel(16);
            let handle = tokio::spawn(async move {
                verify(username, tx).await;
            });
            let _guard = AbortOnDrop(handle.abort_handle());
            while let Some(ev) = rx.recv().await {
                if output.send(ev).await.is_err() {
                    break;
                }
            }
        })
    })
}

async fn verify(username: String, mut status_tx: tokio::sync::mpsc::Sender<Event>) {
    let send = |tx: &mut tokio::sync::mpsc::Sender<Event>, ev: Event| {
        let _ = tx.try_send(ev);
    };

    if !fingerprint_enabled() {
        send(
            &mut status_tx,
            Event::Unavailable("fingerprint disabled in settings".into()),
        );
        return;
    }

    let conn = match Connection::system().await {
        Ok(c) => c,
        Err(e) => {
            send(
                &mut status_tx,
                Event::Unavailable(format!("fingerprint bus: {e}")),
            );
            return;
        }
    };

    let manager = match FprintManagerProxy::new(&conn).await {
        Ok(m) => m,
        Err(e) => {
            send(
                &mut status_tx,
                Event::Unavailable(format!("fingerprint manager: {e}")),
            );
            return;
        }
    };

    let devices = match manager.get_devices().await {
        Ok(d) => d,
        Err(e) => {
            send(
                &mut status_tx,
                Event::Unavailable(format!("fingerprint devices: {e}")),
            );
            return;
        }
    };

    if devices.is_empty() {
        send(
            &mut status_tx,
            Event::Unavailable("no fingerprint reader".into()),
        );
        return;
    }

    let mut best: Option<(OwnedObjectPath, usize)> = None;
    for path in &devices {
        let n = match FprintDeviceProxy::builder(&conn).path(path).build().await {
            Ok(dev) => dev
                .list_enrolled_fingers(&username)
                .await
                .map(|f| f.len())
                .unwrap_or(0),
            Err(_) => 0,
        };
        match &best {
            Some((_, cur)) if n <= *cur => {}
            _ => best = Some((path.clone(), n)),
        }
    }

    let Some((device_path, enrolled)) = best else {
        send(
            &mut status_tx,
            Event::Unavailable("no fingerprint reader".into()),
        );
        return;
    };

    if enrolled == 0 {
        send(
            &mut status_tx,
            Event::Unavailable("no enrolled fingerprints".into()),
        );
        return;
    }

    let device = match FprintDeviceProxy::builder(&conn)
        .path(&device_path)
        .build()
        .await
    {
        Ok(d) => d,
        Err(e) => {
            send(
                &mut status_tx,
                Event::Unavailable(format!("fingerprint device: {e}")),
            );
            return;
        }
    };

    let mut preparing_sent = false;
    let mut claim_result = Err(zbus::Error::Failure("claim not attempted".into()));
    for attempt in 0..20u32 {
        let claim = device.claim(&username);
        tokio::pin!(claim);
        let slow = tokio::time::sleep(Duration::from_millis(300));
        tokio::pin!(slow);
        let result = loop {
            tokio::select! {
                res = &mut claim => break res,
                () = &mut slow, if !preparing_sent => {
                    send(
                        &mut status_tx,
                        Event::Status("Preparing fingerprint reader…".into()),
                    );
                    preparing_sent = true;
                }
            }
        };
        match result {
            Ok(()) => {
                claim_result = Ok(());
                break;
            }
            Err(e) if claim_busy(&e) => {
                if !preparing_sent {
                    send(
                        &mut status_tx,
                        Event::Status("Preparing fingerprint reader…".into()),
                    );
                    preparing_sent = true;
                }
                let backoff =
                    Duration::from_millis(100 + u64::from(attempt) * 50).min(Duration::from_millis(400));
                tokio::time::sleep(backoff).await;
                claim_result = Err(e);
            }
            Err(e) => {
                claim_result = Err(e);
                break;
            }
        }
    }
    if let Err(e) = claim_result {
        send(
            &mut status_tx,
            Event::Unavailable(format!("fingerprint claim: {e}")),
        );
        return;
    }

    async fn release_device(device: &FprintDeviceProxy<'_>) {
        let _ = device.verify_stop().await;
        let _ = device.release().await;
    }

    let swipe = device
        .scan_type()
        .await
        .map(|s| s == "swipe")
        .unwrap_or(false);
    let place = if swipe {
        "Swipe your finger, or type your password"
    } else {
        "Place your finger, or type your password"
    };
    send(&mut status_tx, Event::Status(place.into()));

    let dbus = match zbus::fdo::DBusProxy::new(&conn).await {
        Ok(d) => d,
        Err(e) => {
            release_device(&device).await;
            send(
                &mut status_tx,
                Event::Unavailable(format!("fingerprint dbus: {e}")),
            );
            return;
        }
    };
    let mut name_owner = match dbus.receive_name_owner_changed().await {
        Ok(s) => s,
        Err(e) => {
            release_device(&device).await;
            send(
                &mut status_tx,
                Event::Unavailable(format!("fingerprint watch: {e}")),
            );
            return;
        }
    };

    let mut tries_left: u32 = 5;

    while tries_left > 0 {
        let mut status = match device.receive_verify_status().await {
            Ok(s) => s,
            Err(e) => {
                send(
                    &mut status_tx,
                    Event::Failed(format!("fingerprint status: {e}")),
                );
                break;
            }
        };
        let mut finger_sel = match device.receive_verify_finger_selected().await {
            Ok(s) => s,
            Err(e) => {
                send(
                    &mut status_tx,
                    Event::Failed(format!("fingerprint finger: {e}")),
                );
                break;
            }
        };

        if let Err(e) = device.verify_start("any").await {
            let msg = e.to_string();
            if msg.contains("NoEnrolledPrints") {
                send(
                    &mut status_tx,
                    Event::Unavailable("no enrolled fingerprints".into()),
                );
            } else {
                send(
                    &mut status_tx,
                    Event::Failed(format!("fingerprint start: {e}")),
                );
            }
            break;
        }

        let outcome = tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                tokio::select! {
                    Some(sig) = name_owner.next() => {
                        if let Ok(args) = sig.args() {
                            if args.name() == BUS_NAME && args.new_owner().is_none() {
                                return String::from("verify-disconnected");
                            }
                        }
                    }
                    Some(sig) = finger_sel.next() => {
                        if let Ok(args) = sig.args() {
                            if args.finger_name != "any" {
                                let text = if swipe {
                                    format!("Swipe {} or type your password", pretty_finger(&args.finger_name))
                                } else {
                                    format!("Place {} or type your password", pretty_finger(&args.finger_name))
                                };
                                send(&mut status_tx, Event::Status(text));
                            }
                        }
                    }
                    Some(sig) = status.next() => {
                        if let Ok(args) = sig.args() {
                            if args.done {
                                return args.result.clone();
                            }
                            if let Some(msg) = retry_message(&args.result, swipe) {
                                send(&mut status_tx, Event::Status(msg.into()));
                            }
                        }
                    }
                }
            }
        })
        .await;

        let _ = device.verify_stop().await;

        let result = match outcome {
            Ok(r) => r,
            Err(_) => {
                send(&mut status_tx, Event::Status(place.into()));
                continue;
            }
        };

        match result.as_str() {
            "verify-match" => {
                send(&mut status_tx, Event::Matched);
                break;
            }
            "verify-no-match" | "verify-disconnected" | "verify-unknown-error" => {
                tries_left = tries_left.saturating_sub(1);
                send(
                    &mut status_tx,
                    Event::Status(
                        "Fingerprint did not match — try again or type your password".into(),
                    ),
                );
            }
            other => {
                tries_left = tries_left.saturating_sub(1);
                send(
                    &mut status_tx,
                    Event::Status(format!(
                        "Fingerprint error ({other}) — try again or type your password"
                    )),
                );
            }
        }
    }

    release_device(&device).await;
}

fn claim_busy(err: &zbus::Error) -> bool {
    let s = err.to_string();
    s.contains("AlreadyInUse") || s.contains("already claimed") || s.contains("already in use")
}

fn pretty_finger(finger: &str) -> String {
    match finger {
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
    }
}

fn retry_message(result: &str, swipe: bool) -> Option<&'static str> {
    match result {
        "verify-retry-scan" | "verify-remove-and-retry" => None,
        "verify-swipe-too-short" => Some("Swipe was too short, try again"),
        "verify-finger-not-centered" => Some("Center your finger on the reader and try again"),
        "verify-too-fast" => Some(if swipe {
            "Swipe was too fast, try again"
        } else {
            "Finger was removed too quickly, try again"
        }),
        _ => None,
    }
}
