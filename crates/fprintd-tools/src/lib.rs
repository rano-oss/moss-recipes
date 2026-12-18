// SPDX-FileCopyrightText: 2026 fprintd-rs contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shared D-Bus helpers for the stock-compatible `fprintd-*` CLI tools.

#![cfg(target_os = "linux")]

use futures_util::StreamExt;
use zbus::proxy;
use zbus::{Connection, OwnedObjectPath};

#[proxy(
    default_service = "net.reactivated.Fprint",
    interface = "net.reactivated.Fprint.Manager",
    default_path = "/net/reactivated/Fprint/Manager"
)]
pub trait FprintManager {
    #[zbus(name = "GetDevices")]
    fn get_devices(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
}

#[proxy(
    default_service = "net.reactivated.Fprint",
    interface = "net.reactivated.Fprint.Device"
)]
pub trait FprintDevice {
    fn claim(&self, username: &str) -> zbus::Result<()>;
    fn release(&self) -> zbus::Result<()>;
    #[zbus(name = "ListEnrolledFingers")]
    fn list_enrolled_fingers(&self, username: &str) -> zbus::Result<Vec<String>>;
    #[zbus(name = "EnrollStart")]
    fn enroll_start(&self, finger_name: &str) -> zbus::Result<()>;
    #[zbus(name = "EnrollStop")]
    fn enroll_stop(&self) -> zbus::Result<()>;
    #[zbus(name = "VerifyStart")]
    fn verify_start(&self, finger_name: &str) -> zbus::Result<()>;
    #[zbus(name = "VerifyStop")]
    fn verify_stop(&self) -> zbus::Result<()>;
    #[zbus(name = "DeleteEnrolledFingers")]
    fn delete_enrolled_fingers(&self, username: &str) -> zbus::Result<()>;
    #[zbus(name = "DeleteEnrolledFingers2")]
    fn delete_enrolled_fingers2(&self) -> zbus::Result<()>;
    #[zbus(name = "DeleteEnrolledFinger")]
    fn delete_enrolled_finger(&self, finger_name: &str) -> zbus::Result<()>;

    #[zbus(property)]
    fn name(&self) -> zbus::Result<String>;

    #[zbus(signal, name = "EnrollStatus")]
    fn enroll_status(&self, result: String, done: bool) -> zbus::Result<()>;
    #[zbus(signal, name = "VerifyStatus")]
    fn verify_status(&self, result: String, done: bool) -> zbus::Result<()>;
    #[zbus(signal, name = "VerifyFingerSelected")]
    fn verify_finger_selected(&self, finger_name: String) -> zbus::Result<()>;
}

pub async fn connect() -> zbus::Result<Connection> {
    Connection::system().await
}

pub async fn first_device(conn: &Connection) -> Result<OwnedObjectPath, String> {
    let manager = FprintManagerProxy::new(conn)
        .await
        .map_err(|e| format!("manager: {e}"))?;
    let devices = manager
        .get_devices()
        .await
        .map_err(|e| format!("GetDevices: {e}"))?;
    if devices.is_empty() {
        return Err("no devices found".into());
    }
    println!("found {} devices", devices.len());
    for path in &devices {
        println!("Device at {path}");
    }
    Ok(devices[0].clone())
}

pub async fn open_device<'a>(
    conn: &'a Connection,
    path: &'a OwnedObjectPath,
) -> Result<FprintDeviceProxy<'a>, String> {
    FprintDeviceProxy::builder(conn)
        .path(path)
        .build()
        .await
        .map_err(|e| format!("device proxy: {e}"))
}

pub fn default_username() -> String {
    // Prefer the calling user; fall back to empty (daemon resolves to caller).
    std::env::var("USER").unwrap_or_default()
}

pub fn finger_or_any(finger: Option<&str>) -> &str {
    match finger {
        Some(f) if !f.is_empty() => f,
        _ => "any",
    }
}

/// Print enroll progress until a terminal status.
pub async fn watch_enroll(device: &FprintDeviceProxy<'_>) -> Result<String, String> {
    let mut status = device
        .receive_enroll_status()
        .await
        .map_err(|e| format!("EnrollStatus match: {e}"))?;
    loop {
        let Some(sig) = status.next().await else {
            return Err("enroll signal stream ended".into());
        };
        let args = sig.args().map_err(|e| format!("EnrollStatus args: {e}"))?;
        println!("{}", args.result);
        if args.done {
            return Ok(args.result.clone());
        }
    }
}

/// Print verify progress until a terminal status.
pub async fn watch_verify(device: &FprintDeviceProxy<'_>) -> Result<String, String> {
    let mut status = device
        .receive_verify_status()
        .await
        .map_err(|e| format!("VerifyStatus match: {e}"))?;
    let mut finger = device
        .receive_verify_finger_selected()
        .await
        .map_err(|e| format!("VerifyFingerSelected match: {e}"))?;
    loop {
        tokio::select! {
            Some(sig) = finger.next() => {
                if let Ok(args) = sig.args() {
                    println!("Verifying finger {}", args.finger_name);
                }
            }
            Some(sig) = status.next() => {
                let args = sig.args().map_err(|e| format!("VerifyStatus args: {e}"))?;
                println!("{}", args.result);
                if args.done {
                    return Ok(args.result.clone());
                }
            }
            else => return Err("verify signal stream ended".into()),
        }
    }
}
