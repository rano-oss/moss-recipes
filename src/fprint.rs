// Copyright 2026 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

//! Parallel fingerprint verify via `net.reactivated.Fprint` (outside greetd PAM).
//!
//! Used by the greeter so the password field can stay open while the sensor listens.
//! On match, a short-lived ticket under `/run/cosmic-fprint/` lets PAM admit the user
//! without a second finger swipe.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use zbus::proxy;
use zbus::{Connection, OwnedObjectPath};

const BUS_NAME: &str = "net.reactivated.Fprint";
const TICKET_DIR: &str = "/run/cosmic-fprint";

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

/// Greeter ticket (`/run/cosmic-fprint/`), readable by root `pam_exec`.
pub fn write_greeter_ticket(username: &str) -> std::io::Result<()> {
    let dir = Path::new(TICKET_DIR);
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        dir.join(format!("ok:{username}")),
        format!("{}\n", ticket_timestamp()),
    )
}

/// Lock-screen ticket under the user's runtime dir.
pub fn write_lock_ticket() -> std::io::Result<()> {
    let dir = dirs::runtime_dir()
        .ok_or_else(|| std::io::Error::other("no XDG_RUNTIME_DIR"))?
        .join("cosmic-fprint");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("ok"), format!("{}\n", ticket_timestamp()))
}

pub fn clear_greeter_ticket(username: &str) {
    let _ = std::fs::remove_file(Path::new(TICKET_DIR).join(format!("ok:{username}")));
}

pub fn clear_lock_ticket() {
    if let Some(runtime) = dirs::runtime_dir() {
        let _ = std::fs::remove_file(runtime.join("cosmic-fprint/ok"));
    }
}

/// Aborts a Tokio task when dropped — used so iced stream abort also cancels verify
/// (otherwise the Claim is held forever after unlock).
pub struct AbortOnDrop(pub tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Listen for a fingerprint match for `username` until cancelled or exhausted.
pub async fn verify(username: String, mut status_tx: tokio::sync::mpsc::Sender<Event>) {
    let send = |tx: &mut tokio::sync::mpsc::Sender<Event>, ev: Event| {
        let _ = tx.try_send(ev);
    };

    let conn = match Connection::system().await {
        Ok(c) => c,
        Err(e) => {
            send(&mut status_tx, Event::Unavailable(format!("fingerprint bus: {e}")));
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

    // Claim may USB-recover after sleep. Only show Preparing if Open takes >300ms so a
    // fast Claim does not flash away from the static place-finger hint.
    //
    // RestartFingerprint aborts the previous verify task before it can Release; the name
    // watcher clears Claim only after the old D-Bus connection drops — retry AlreadyInUse
    // instead of surfacing Unavailable (which stops the lock-screen fingerprint task).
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
                let backoff = Duration::from_millis(100 + u64::from(attempt) * 50).min(Duration::from_millis(400));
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

    // Always Release on every exit path (including match). Skipping Release and relying on
    // connection-drop alone races with iced aborting the parent stream while this task
    // keeps the D-Bus connection — leaving the device AlreadyInUse for lock/settings.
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
                            // Only treat a *lost* name as disconnect — ownership churn
                            // (or unrelated NameOwnerChanged noise) used to abort verify
                            // and show "device disconnected" after a wrong finger.
                            if args.name() == BUS_NAME && args.new_owner().is_none() {
                                return String::from("verify-disconnected");
                            }
                        }
                    }
                    Some(sig) = finger_sel.next() => {
                        if let Ok(args) = sig.args() {
                            // "any" rewrites the same place hint with different wording —
                            // skip to avoid flicker on every VerifyStart restart.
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
                send(
                    &mut status_tx,
                    Event::Status(place.into()),
                );
                // Keep listening after timeout — start another verify round.
                continue;
            }
        };

        match result.as_str() {
            "verify-match" => {
                send(&mut status_tx, Event::Matched);
                break;
            }
            // Wrong finger / sensor PROTO quirks often arrive as no-match *or*
            // disconnected — keep listening either way instead of giving up.
            // Soft no-READY settle is Busy in the native driver, so terminal no-match
            // here means a real armed scan.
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
                    Event::Status(format!("Fingerprint error ({other}) — try again or type your password")),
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
        // Soft wake/settle retries — keep the steady place Status (different wording here
        // was a visible flicker; daemon also suppresses these for native BMKT).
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
