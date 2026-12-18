//! XDG paths + config.toml.
//!
//! config: $XDG_CONFIG_HOME/work_tracker/config.toml (default ~/.config/...)
//! data:   $XDG_DATA_HOME/work_tracker/tracker.db    (default ~/.local/share/...)

use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::PathBuf;
use std::process::Command;

const APP: &str = "work_tracker";

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Local UTC offset in minutes (e.g. -360 for CST). std has no timezone
    /// support; if unset, falls back to `date +%z` at startup.
    pub utc_offset_minutes: Option<i64>,
}

fn xdg(var: &str, fallback: &str) -> Result<PathBuf> {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => Ok(PathBuf::from(v)),
        _ => {
            let home = std::env::var_os("HOME").context("$HOME not set")?;
            Ok(PathBuf::from(home).join(fallback))
        }
    }
}

pub fn config_path() -> Result<PathBuf> {
    Ok(xdg("XDG_CONFIG_HOME", ".config")?
        .join(APP)
        .join("config.toml"))
}

pub fn db_path() -> Result<PathBuf> {
    let dir = xdg("XDG_DATA_HOME", ".local/share")?.join(APP);
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir.join("tracker.db"))
}

impl Config {
    pub fn load() -> Result<Self> {
        let path = config_path()?;
        match std::fs::read_to_string(&path) {
            Ok(s) => toml::from_str(&s).with_context(|| format!("parsing {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    /// UTC offset in seconds.
    pub fn offset_secs(&self) -> i64 {
        self.utc_offset_minutes
            .map(|m| m * 60)
            .or_else(system_offset)
            .unwrap_or(0)
    }
}

/// Parse `date +%z` ("-0600") into seconds.
fn system_offset() -> Option<i64> {
    let out = Command::new("date").arg("+%z").output().ok()?;
    let s = String::from_utf8(out.stdout).ok()?;
    let s = s.trim();
    let (sign, rest) = match s.as_bytes().first()? {
        b'-' => (-1, &s[1..]),
        b'+' => (1, &s[1..]),
        _ => return None,
    };
    if rest.len() != 4 {
        return None;
    }
    let h: i64 = rest[..2].parse().ok()?;
    let m: i64 = rest[2..].parse().ok()?;
    Some(sign * (h * 3600 + m * 60))
}
