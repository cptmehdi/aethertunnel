use std::fs::File;
use std::path::Path;

use win_resource_builder::{
    manifest::Manifest,
    resource::{CoffMachine, ResourceFile},
    version_info::{Version, VersionInfo},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var("CARGO_CFG_TARGET_OS")? != "windows" {
        return Ok(());
    }

    let mut resources = ResourceFile::new();
    resources.insert_manifest(&Manifest::standard().create()?)?;

    let pkg_version = std::env::var("CARGO_PKG_VERSION")?;
    let mut parts = pkg_version.split('.');
    let major: u16 = parts.next().unwrap_or("0").parse()?;
    let minor: u16 = parts.next().unwrap_or("0").parse()?;
    let patch: u16 = parts.next().unwrap_or("0").parse()?;
    let version = VersionInfo::options()
        .file_description("Aether VPN")
        .company_name("Aether VPN")
        .legal_copyright("Copyright 2026 Aether VPN")
        .create("Aether VPN", "aether-vpn.exe", Version::new(major, minor, patch, 0))?;
    resources.insert_version_info(&version)?;

    let object = Path::new(&std::env::var("OUT_DIR")?).join("aether-vpn-resources.obj");
    resources.write_coff(File::create(&object)?, CoffMachine::cargo_target()?)?;
    println!("cargo::rustc-link-arg-bins={}", object.display());
    Ok(())
}
