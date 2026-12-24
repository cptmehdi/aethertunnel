//! Persistent settings and the small set of Aether connection options.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Wireguard,
    Masque,
    Gool,
    Mim,
}

impl Protocol {
    pub const ALL: [Protocol; 4] = [
        Protocol::Wireguard,
        Protocol::Masque,
        Protocol::Gool,
        Protocol::Mim,
    ];

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Protocol::Wireguard => "WireGuard",
            Protocol::Masque => "MASQUE",
            Protocol::Gool => "Gool",
            Protocol::Mim => "MIM",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Protocol::Wireguard => "WIREGUARD",
            Protocol::Masque => "MASQUE",
            Protocol::Gool => "GOOL",
            Protocol::Mim => "MIM",
        }
    }

    pub fn flag(self) -> &'static str {
        match self {
            Protocol::Wireguard => "--wg",
            Protocol::Masque => "--masque",
            Protocol::Gool => "--gool",
            Protocol::Mim => "--mim",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanMode {
    Turbo,
    Balanced,
    Thorough,
    Verified,
    Ironclad,
}

impl ScanMode {
    pub const ALL: [ScanMode; 5] = [
        ScanMode::Turbo,
        ScanMode::Balanced,
        ScanMode::Thorough,
        ScanMode::Verified,
        ScanMode::Ironclad,
    ];

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            ScanMode::Turbo => "Turbo",
            ScanMode::Balanced => "Balanced",
            ScanMode::Thorough => "Thorough",
            ScanMode::Verified => "Verified",
            ScanMode::Ironclad => "Ironclad",
        }
    }

    pub fn arg(self) -> &'static str {
        match self {
            ScanMode::Turbo => "turbo",
            ScanMode::Balanced => "balanced",
            ScanMode::Thorough => "thorough",
            ScanMode::Verified => "verified",
            ScanMode::Ironclad => "ironclad",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IpMode {
    Ipv4,
    Ipv6,
    Dual,
}

impl IpMode {
    pub const ALL: [IpMode; 3] = [IpMode::Ipv4, IpMode::Ipv6, IpMode::Dual];

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            IpMode::Ipv4 => "IPv4",
            IpMode::Ipv6 => "IPv6",
            IpMode::Dual => "Dual",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            IpMode::Ipv4 => "IPV4",
            IpMode::Ipv6 => "IPV6",
            IpMode::Dual => "DUAL",
        }
    }

    pub fn flag(self) -> &'static str {
        match self {
            IpMode::Ipv4 => "-4",
            IpMode::Ipv6 => "-6",
            IpMode::Dual => "--dual",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Noize {
    Auto,
    Off,
    Light,
    Balanced,
    Firewall,
    Gfw,
    Aggressive,
}

impl Noize {
    pub const ALL: [Noize; 7] = [
        Noize::Auto,
        Noize::Off,
        Noize::Light,
        Noize::Balanced,
        Noize::Firewall,
        Noize::Gfw,
        Noize::Aggressive,
    ];

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Noize::Auto => "Auto",
            Noize::Off => "Off",
            Noize::Light => "Light",
            Noize::Balanced => "Balanced",
            Noize::Firewall => "Firewall",
            Noize::Gfw => "GFW",
            Noize::Aggressive => "Aggressive",
        }
    }

    pub fn arg(self) -> Option<&'static str> {
        match self {
            Noize::Auto => None,
            Noize::Off => Some("off"),
            Noize::Light => Some("light"),
            Noize::Balanced => Some("balanced"),
            Noize::Firewall => Some("firewall"),
            Noize::Gfw => Some("gfw"),
            Noize::Aggressive => Some("aggressive"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    System,
    Dark,
    Light,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Dark, Appearance::Light];

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Dark => "Dark",
            Appearance::Light => "Light",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub protocol: Protocol,
    pub scan: ScanMode,
    pub ip: IpMode,
    pub noize: Noize,
    pub quick_reconnect: bool,
    pub appearance: Appearance,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            protocol: Protocol::Wireguard,
            scan: ScanMode::Balanced,
            ip: IpMode::Ipv4,
            noize: Noize::Auto,
            quick_reconnect: true,
            appearance: Appearance::System,
        }
    }
}

impl Settings {
    pub fn load(data_dir: &Path) -> Settings {
        let path = data_dir.join("settings.json");
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) {
        if fs::create_dir_all(data_dir).is_err() {
            return;
        }
        let Ok(text) = serde_json::to_string_pretty(self) else {
            return;
        };
        let path = data_dir.join("settings.json");
        let temp = data_dir.join("settings.json.tmp");
        if fs::write(&temp, text).is_ok() {
            let _ = fs::rename(temp, path);
        }
    }
}

/// Files used by the app: the bundled core and the per-user data directory.
#[derive(Clone, Debug)]
pub struct Paths {
    pub assets_dir: PathBuf,
    pub data_dir: PathBuf,
}

impl Paths {
    pub fn discover() -> Paths {
        let exe_dir = env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf));

        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(dir) = env::var_os("AETHER_VPN_ASSETS") {
            candidates.push(PathBuf::from(dir));
        }
        if let Some(dir) = &exe_dir {
            for levels in 0..4 {
                let mut base = dir.clone();
                for _ in 0..levels {
                    base.pop();
                }
                candidates.push(base.join("assets"));
            }
        }
        if let Ok(cwd) = env::current_dir() {
            candidates.push(cwd.join("assets"));
        }

        let assets_dir = candidates
            .into_iter()
            .find(|dir| dir.join("aether.exe").is_file())
            .or_else(|| exe_dir.as_ref().map(|dir| dir.join("assets")))
            .or_else(|| env::current_dir().ok().map(|dir| dir.join("assets")))
            .unwrap_or_else(|| PathBuf::from("assets"));

        let data_dir = env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|dir| dir.join("AetherVPN"))
            .or_else(|| exe_dir.map(|dir| dir.join("data")))
            .unwrap_or_else(|| PathBuf::from("data"));

        Paths {
            assets_dir,
            data_dir,
        }
    }

    /// Create the data directory and seed the Aether identity on first run.
    pub fn prepare(&self) -> Result<(), String> {
        fs::create_dir_all(&self.data_dir)
            .map_err(|err| format!("Could not create the data folder: {err}"))?;

        let seed_config = self.assets_dir.join("aether.toml");
        let config = self.config_path();
        if !config.exists() && seed_config.is_file() {
            fs::copy(&seed_config, &config)
                .map_err(|err| format!("Could not copy the Aether identity: {err}"))?;
        }

        let seed_last = self.assets_dir.join("aether-lastconn.toml");
        let last = self.data_dir.join("aether-lastconn.toml");
        if !last.exists() && seed_last.is_file() {
            let _ = fs::copy(&seed_last, &last);
        }
        Ok(())
    }

    pub fn exe_path(&self) -> PathBuf {
        self.assets_dir.join("aether.exe")
    }

    pub fn config_path(&self) -> PathBuf {
        self.data_dir.join("aether.toml")
    }

    pub fn log_path(&self) -> PathBuf {
        self.data_dir.join("aether.log")
    }

    #[allow(dead_code)]
    pub fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe() {
        let settings = Settings::default();
        assert_eq!(settings.protocol, Protocol::Wireguard);
        assert!(settings.quick_reconnect);
        assert_eq!(settings.appearance, Appearance::System);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let parsed: Settings = serde_json::from_str(r#"{"appearance":"light"}"#).unwrap();
        assert_eq!(parsed.appearance, Appearance::Light);
        assert_eq!(parsed.protocol, Protocol::Wireguard);
    }

    #[test]
    fn old_system_proxy_field_is_ignored() {
        let parsed: Settings =
            serde_json::from_str(r#"{"system_proxy":true,"appearance":"dark"}"#).unwrap();
        assert_eq!(parsed.appearance, Appearance::Dark);
        assert!(parsed.quick_reconnect);
    }
}
