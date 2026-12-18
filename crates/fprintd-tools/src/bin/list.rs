// SPDX-FileCopyrightText: 2026 fprintd-rs contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(target_os = "linux")]

use clap::Parser;
use fprintd_tools::{connect, default_username, first_device, open_device};

#[derive(Parser)]
#[command(name = "fprintd-list", about = "List enrolled fingerprints")]
struct Args {
    /// Username whose prints to list (default: current user).
    username: Option<String>,
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let username = args.username.unwrap_or_else(default_username);

    if let Err(e) = run(&username).await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

async fn run(username: &str) -> Result<(), String> {
    let conn = connect().await.map_err(|e| format!("system bus: {e}"))?;
    let path = first_device(&conn).await?;
    println!("Using device {path}");
    let device = open_device(&conn, &path).await?;
    let name = device.name().await.unwrap_or_else(|_| "device".into());

    let fingers = device
        .list_enrolled_fingers(username)
        .await
        .map_err(|e| format!("ListEnrolledFingers: {e}"))?;

    if fingers.is_empty() {
        println!("User {username} has no fingers enrolled for {name}.");
    } else {
        println!("User {username} has fingers enrolled for {name}:");
        for finger in fingers {
            println!(" - {finger}");
        }
    }
    Ok(())
}
