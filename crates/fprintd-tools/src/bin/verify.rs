// SPDX-FileCopyrightText: 2026 fprintd-rs contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(target_os = "linux")]

use clap::Parser;
use fprintd_tools::{
    connect, default_username, finger_or_any, first_device, open_device, watch_verify,
};

#[derive(Parser)]
#[command(name = "fprintd-verify", about = "Verify a fingerprint")]
struct Args {
    /// Username to verify (default: current user).
    username: Option<String>,
    /// Finger to verify (default: any).
    #[arg(short = 'f', long = "finger")]
    finger: Option<String>,
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let username = args.username.unwrap_or_else(default_username);

    if let Err(e) = run(&username, args.finger.as_deref()).await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

async fn run(username: &str, finger: Option<&str>) -> Result<(), String> {
    let conn = connect().await.map_err(|e| format!("system bus: {e}"))?;
    let path = first_device(&conn).await?;
    println!("Using device {path}");
    let device = open_device(&conn, &path).await?;

    device
        .claim(username)
        .await
        .map_err(|e| format!("Claim: {e}"))?;

    let finger = finger_or_any(finger);
    println!("Verifying finger {finger}");

    if let Err(e) = device.verify_start(finger).await {
        let _ = device.release().await;
        return Err(format!("VerifyStart: {e}"));
    }

    let result = watch_verify(&device).await;
    let _ = device.verify_stop().await;

    match result {
        Ok(status) if status == "verify-match" => {
            println!("Verify result: {status} (done)");
            Ok(())
        }
        Ok(status) => {
            let _ = device.release().await;
            Err(format!("Verify result: {status} (done)"))
        }
        Err(e) => {
            let _ = device.release().await;
            Err(e)
        }
    }
}
