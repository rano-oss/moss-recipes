// Copyright 2026 System76 <info@system76.com>
// SPDX-License-Identifier: GPL-3.0-only

//! Must match `cosmic-greeter` `com.system76.CosmicFprint` config.

use cosmic_config::{Config, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};
use serde::{Deserialize, Serialize};

pub const APP_ID: &str = "com.system76.CosmicFprint";
pub const CONFIG_VERSION: u64 = 1;

#[derive(Clone, Debug, PartialEq, CosmicConfigEntry, Deserialize, Serialize)]
#[version = 1]
#[id = "com.system76.CosmicFprint"]
pub struct FprintConfig {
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

    pub fn write_login_enabled(enabled: bool) -> Self {
        let mut cfg = Self::load();
        cfg.login_enabled = enabled;
        if let Ok(helper) = Config::new(APP_ID, CONFIG_VERSION) {
            let _ = cfg.write_entry(&helper);
        }
        cfg
    }
}
