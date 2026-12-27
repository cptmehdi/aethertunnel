//! Persistent settings and the small set of Aether connection options.

use std::fs;
use std::path::Path;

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

/// Which VPN engine the app connects through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VpnMode {
    Aether,
    Firefox,
}

impl VpnMode {
    pub const ALL: [VpnMode; 2] = [VpnMode::Aether, VpnMode::Firefox];

    pub fn label(self) -> &'static str {
        match self {
            VpnMode::Aether => "Aether",
            VpnMode::Firefox => "Firefox",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            VpnMode::Aether => "AETHER",
            VpnMode::Firefox => "FIREFOX",
        }
    }
}

/// Firefox VPN's upstream transport (`proxy.transport` of the Firefox core).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FirefoxTransport {
    H1,
    H2,
    H3,
}

impl FirefoxTransport {
    pub const ALL: [FirefoxTransport; 3] = [
        FirefoxTransport::H1,
        FirefoxTransport::H2,
        FirefoxTransport::H3,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FirefoxTransport::H1 => "HTTP/1.1",
            FirefoxTransport::H2 => "HTTP/2",
            FirefoxTransport::H3 => "HTTP/3",
        }
    }

    pub fn arg(self) -> &'static str {
        match self {
            FirefoxTransport::H1 => "h1",
            FirefoxTransport::H2 => "h2",
            FirefoxTransport::H3 => "h3",
        }
    }
}

/// Firefox VPN's IP version for connections to Mozilla's servers
/// (`proxy.ip_version` of the Firefox core).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirefoxIp {
    Auto,
    Dual,
    Ipv6First,
    Ipv4,
    Ipv6,
}

impl FirefoxIp {
    pub const ALL: [FirefoxIp; 5] = [
        FirefoxIp::Auto,
        FirefoxIp::Dual,
        FirefoxIp::Ipv6First,
        FirefoxIp::Ipv4,
        FirefoxIp::Ipv6,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FirefoxIp::Auto => "Auto",
            FirefoxIp::Dual => "Dual",
            FirefoxIp::Ipv6First => "IPv6 first",
            FirefoxIp::Ipv4 => "IPv4",
            FirefoxIp::Ipv6 => "IPv6",
        }
    }

    pub fn arg(self) -> &'static str {
        match self {
            FirefoxIp::Auto => "auto",
            FirefoxIp::Dual => "dual",
            FirefoxIp::Ipv6First => "ipv6_first",
            FirefoxIp::Ipv4 => "ipv4",
            FirefoxIp::Ipv6 => "ipv6",
        }
    }
}

/// Region whose sites and networks skip Firefox VPN and go directly
/// (`routing.region` / `routing.enabled` of the Firefox core).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BypassRegion {
    Off,
    Iran,
    China,
    Russia,
    Afghanistan,
    Turkey,
    Indonesia,
    Brazil,
}

impl BypassRegion {
    pub const ALL: [BypassRegion; 8] = [
        BypassRegion::Off,
        BypassRegion::Iran,
        BypassRegion::China,
        BypassRegion::Russia,
        BypassRegion::Afghanistan,
        BypassRegion::Turkey,
        BypassRegion::Indonesia,
        BypassRegion::Brazil,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BypassRegion::Off => "Off",
            BypassRegion::Iran => "Iran",
            BypassRegion::China => "China",
            BypassRegion::Russia => "Russia",
            BypassRegion::Afghanistan => "Afghanistan",
            BypassRegion::Turkey => "Turkey",
            BypassRegion::Indonesia => "Indonesia",
            BypassRegion::Brazil => "Brazil",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            BypassRegion::Off => "",
            BypassRegion::Iran => "ir",
            BypassRegion::China => "cn",
            BypassRegion::Russia => "ru",
            BypassRegion::Afghanistan => "af",
            BypassRegion::Turkey => "tr",
            BypassRegion::Indonesia => "id",
            BypassRegion::Brazil => "br",
        }
    }

    pub fn enabled(self) -> bool {
        self != BypassRegion::Off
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
    pub mode: VpnMode,
    pub protocol: Protocol,
    pub scan: ScanMode,
    pub ip: IpMode,
    pub noize: Noize,
    pub quick_reconnect: bool,
    pub firefox_country: String,
    pub firefox_transport: FirefoxTransport,
    pub firefox_ip: FirefoxIp,
    pub firefox_bypass: BypassRegion,
    pub appearance: Appearance,
}

/// Subfolder of the app's data folder that belongs to Firefox mode.
pub const FIREFOX_DIR: &str = "firefox";

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: VpnMode::Aether,
            protocol: Protocol::Wireguard,
            scan: ScanMode::Balanced,
            ip: IpMode::Ipv4,
            noize: Noize::Auto,
            quick_reconnect: true,
            firefox_country: String::new(),
            firefox_transport: FirefoxTransport::H2,
            firefox_ip: FirefoxIp::Auto,
            firefox_bypass: BypassRegion::Off,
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
