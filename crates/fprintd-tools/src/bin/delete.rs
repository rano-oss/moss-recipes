// SPDX-FileCopyrightText: 2026 fprintd-rs contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(target_os = "linux")]

use clap::Parser;
use fprintd_tools::{connect, default_username, first_device, open_device};

#[derive(Parser)]
#[command(
    name = "fprintd-delete",
    about = "Delete enrolled fingerprints for a user"
)]
struct Args {
    /// Username whose prints to delete (default: current user).
    username: Option<String>,
    /// Delete only this finger. Without -f, deletes all enrolled fingers for the user.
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

    let result = if let Some(finger) = finger {
        match device.delete_enrolled_finger(finger).await {
            Ok(()) => {
                println!("Deleted {finger} for {username}.");
                Ok(())
            }
            Err(e) => Err(format!("DeleteEnrolledFinger: {e}")),
        }
    } else {
        match device.delete_enrolled_fingers(username).await {
            Ok(()) => {
                println!("Deleted enrolled fingerprints for {username}.");
                Ok(())
            }
            Err(e) => Err(format!("DeleteEnrolledFingers: {e}")),
        }
    };

    let _ = device.release().await;
    result
}
