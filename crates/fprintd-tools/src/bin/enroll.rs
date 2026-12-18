// SPDX-FileCopyrightText: 2026 fprintd-rs contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(target_os = "linux")]

use clap::Parser;
use fprintd_tools::{
    connect, default_username, finger_or_any, first_device, open_device, watch_enroll,
};

#[derive(Parser)]
#[command(name = "fprintd-enroll", about = "Enroll a fingerprint")]
struct Args {
    /// Username to enroll for (default: current user).
    username: Option<String>,
    /// Finger to enroll (default: right-index-finger).
    #[arg(short = 'f', long = "finger", default_value = "right-index-finger")]
    finger: String,
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let username = args.username.unwrap_or_else(default_username);

    if let Err(e) = run(&username, &args.finger).await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

async fn run(username: &str, finger: &str) -> Result<(), String> {
    let conn = connect().await.map_err(|e| format!("system bus: {e}"))?;
    let path = first_device(&conn).await?;
    println!("Using device {path}");
    let device = open_device(&conn, &path).await?;

    device
        .claim(username)
        .await
        .map_err(|e| format!("Claim: {e}"))?;

    let finger = finger_or_any(Some(finger));
    println!("Enrolling {finger} finger.");

    if let Err(e) = device.enroll_start(finger).await {
        let _ = device.release().await;
        return Err(format!("EnrollStart: {e}"));
    }

    let result = watch_enroll(&device).await;
    let _ = device.enroll_stop().await;

    match result {
        Ok(status) if status == "enroll-completed" => {
            // Match stock pam_fprintd: leave claim for NameOwnerChanged teardown on success.
            println!("Enroll result: {status}");
            Ok(())
        }
        Ok(status) => {
            let _ = device.release().await;
            Err(format!("Enroll result: {status}"))
        }
        Err(e) => {
            let _ = device.release().await;
            Err(e)
        }
    }
}
