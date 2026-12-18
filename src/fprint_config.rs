// Copyright 2026 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

//! User preference: whether fingerprint may be used at login / lock.
//! Stored as cosmic-config `com.system76.CosmicFprint` so settings and greeter agree.

use cosmic_config::{Config, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};
use serde::{Deserialize, Serialize};

pub const APP_ID: &str = "com.system76.CosmicFprint";
pub const CONFIG_VERSION: u64 = 1;

#[derive(Clone, Debug, PartialEq, CosmicConfigEntry, Deserialize, Serialize)]
#[version = 1]
#[id = "com.system76.CosmicFprint"]
pub struct FprintConfig {
    /// When false, lock/login skip fingerprint and password-only is used.
    pub login_enabled: bool,
}

impl Default for FprintConfig {
    fn default() -> Self {
        Self {
            login_enabled: true,
        }
    }
}

impl FprintConfig {
    pub fn load() -> Self {
        let Ok(helper) = Config::new(APP_ID, CONFIG_VERSION) else {
            return Self::default();
        };
        Self::get_entry(&helper)
            .map_err(|(_, cfg)| cfg)
            .unwrap_or_else(|cfg| cfg)
    }

    #[allow(dead_code)]
    pub fn save(&self) -> Result<(), cosmic_config::Error> {
        let helper = Config::new(APP_ID, CONFIG_VERSION)?;
        self.write_entry(&helper)?;
        Ok(())
    }
}
