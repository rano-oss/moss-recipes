// Copyright 2026 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

//! D-Bus client helpers for `net.reactivated.Fprint` (fprintd / fprintd-rs).

use futures_util::StreamExt;
use zbus::proxy;
use zbus::{Connection, OwnedObjectPath, Result as ZResult};

#[proxy(
    default_service = "net.reactivated.Fprint",
    interface = "net.reactivated.Fprint.Manager",
    default_path = "/net/reactivated/Fprint/Manager"
)]
pub trait Manager {
    #[zbus(name = "GetDevices")]
    fn get_devices(&self) -> zbus::Result<Vec<OwnedObjectPath>>;

    #[zbus(name = "GetDefaultDevice")]
    fn get_default_device(&self) -> zbus::Result<OwnedObjectPath>;
}

#[proxy(
    default_service = "net.reactivated.Fprint",
    interface = "net.reactivated.Fprint.Device"
)]
pub trait Device {
    fn claim(&self, username: &str) -> zbus::Result<()>;
    fn release(&self) -> zbus::Result<()>;

    #[zbus(name = "ListEnrolledFingers")]
    fn list_enrolled_fingers(&self, username: &str) -> zbus::Result<Vec<String>>;

    #[zbus(name = "DeleteEnrolledFinger")]
    fn delete_enrolled_finger(&self, finger_name: &str) -> zbus::Result<()>;

    #[zbus(name = "DeleteEnrolledFingers2")]
    fn delete_enrolled_fingers2(&self) -> zbus::Result<()>;

    #[zbus(name = "EnrollStart")]
    fn enroll_start(&self, finger_name: &str) -> zbus::Result<()>;

    #[zbus(name = "EnrollStop")]
    fn enroll_stop(&self) -> zbus::Result<()>;

    #[zbus(property)]
    fn name(&self) -> zbus::Result<String>;

    #[zbus(property, name = "num-enroll-stages")]
    fn num_enroll_stages(&self) -> zbus::Result<i32>;

    #[zbus(property, name = "scan-type")]
    fn scan_type(&self) -> zbus::Result<String>;

    #[zbus(signal, name = "EnrollStatus")]
    fn enroll_status(&self, result: String, done: bool) -> zbus::Result<()>;
}

/// Canonical finger names used by fprintd / GNOME Settings.
pub const FINGERS: &[&str] = &[
    "left-thumb",
    "left-index-finger",
    "left-middle-finger",
    "left-ring-finger",
    "left-little-finger",
    "right-thumb",
    "right-index-finger",
    "right-middle-finger",
    "right-ring-finger",
    "right-little-finger",
];

pub async fn system_connection() -> ZResult<Connection> {
    Connection::system().await
}

async fn default_device(conn: &Connection) -> ZResult<DeviceProxy<'_>> {
    let manager = ManagerProxy::new(conn).await?;
    let path = manager.get_default_device().await?;
    Ok(DeviceProxy::builder(conn).path(path).build().await?)
}

pub async fn list_enrolled(conn: &Connection, username: &str) -> ZResult<Vec<String>> {
    let device = default_device(conn).await?;
    device.list_enrolled_fingers(username).await
}

pub async fn device_available(conn: &Connection) -> bool {
    let Ok(manager) = ManagerProxy::new(conn).await else {
        return false;
    };
    manager
        .get_devices()
        .await
        .map(|d| !d.is_empty())
        .unwrap_or(false)
}

/// Progress update during enrollment (`stage` is 1-based scans completed so far).
#[derive(Clone, Debug)]
pub struct EnrollProgress {
    pub result: String,
    pub done: bool,
    pub stage: u32,
    pub stages: u32,
}

fn stage_counts_as_progress(result: &str) -> bool {
    matches!(
        result,
        "enroll-stage-passed" | "enroll-ok" | "enroll-completed"
    )
}

/// Human-readable hint for an enroll status string.
pub fn enroll_status_hint(result: &str, swipe: bool) -> &'static str {
    match result {
        "enroll-retry-scan" => {
            if swipe {
                "Swipe your finger again"
            } else {
                "Place your finger on the reader again"
            }
        }
        "enroll-swipe-too-short" => "Swipe was too short, try again",
        "enroll-finger-not-centered" => "Center your finger on the reader",
        "enroll-remove-and-retry" => "Remove your finger and try again",
        "enroll-too-fast" | "enroll-too-short" => {
            if swipe {
                "Swipe a little slower"
            } else {
                "Keep your finger on the reader a moment longer"
            }
        }
        "enroll-duplicate" => "That finger is already enrolled",
        "enroll-data-full" => "Fingerprint storage is full",
        "enroll-failed" | "enroll-unknown-error" => {
            "Enrollment failed — lift your finger and try again"
        }
        "enroll-disconnected" => "Fingerprint reader disconnected",
        "enroll-stage-passed" | "enroll-ok" => {
            if swipe {
                "Good — swipe again"
            } else {
                "Good — lift and place again"
            }
        }
        "enroll-completed" => "Fingerprint enrolled",
        "enroll-retry-scan" | "enroll-place" | "enroll-swipe" => {
            if swipe {
                "Swipe your finger on the reader"
            } else {
                "Place your finger on the reader"
            }
        }
        _ => {
            if swipe {
                "Swipe your finger on the reader"
            } else {
                "Place your finger on the reader"
            }
        }
    }
}

/// Run enrollment for `finger`, forwarding each `EnrollStatus` to `on_progress`.
pub async fn enroll_finger<F>(
    conn: &Connection,
    username: &str,
    finger: &str,
    mut on_progress: F,
) -> ZResult<()>
where
    F: FnMut(EnrollProgress),
{
    let device = default_device(conn).await?;
    device.claim(username).await?;

    let stages = device
        .num_enroll_stages()
        .await
        .unwrap_or(0)
        .max(0) as u32;
    let swipe = device
        .scan_type()
        .await
        .map(|s| s == "swipe")
        .unwrap_or(false);

    let mut stream = match device.receive_enroll_status().await {
        Ok(s) => s,
        Err(e) => {
            let _ = device.release().await;
            return Err(e);
        }
    };

    if let Err(e) = device.enroll_start(finger).await {
        let _ = device.release().await;
        return Err(e);
    }

    on_progress(EnrollProgress {
        result: if swipe {
            "enroll-swipe".into()
        } else {
            "enroll-place".into()
        },
        done: false,
        stage: 0,
        stages,
    });

    let mut stage = 0u32;
    let mut final_result = String::from("enroll-failed");

    while let Some(sig) = stream.next().await {
        let Ok(args) = sig.args() else {
            continue;
        };
        if stage_counts_as_progress(&args.result) && !args.done {
            stage = stage.saturating_add(1);
        }
        if args.done && args.result == "enroll-completed" {
            stage = stages.max(stage);
        }
        final_result = args.result.clone();
        let done = args.done;
        on_progress(EnrollProgress {
            result: args.result.clone(),
            done,
            stage,
            stages,
        });
        if done {
            break;
        }
    }

    let _ = device.enroll_stop().await;
    let _ = device.release().await;

    if final_result == "enroll-completed" {
        Ok(())
    } else {
        Err(zbus::Error::Failure(format!(
            "enrollment ended: {final_result}"
        )))
    }
}

pub async fn delete_finger(conn: &Connection, username: &str, finger: &str) -> ZResult<()> {
    let device = default_device(conn).await?;
    device.claim(username).await?;
    let result = device.delete_enrolled_finger(finger).await;
    let _ = device.release().await;
    result
}
