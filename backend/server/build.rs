//! Gives the program its icon and the details Windows shows for it.

use std::path::Path;

fn main() {
    println!("cargo:rerun-if-env-changed=KOPIALENS_BUILD_VERSION");
    const ICON: &str = "../../shell/src-tauri/icons/icon.ico";
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("KOPIALENS_BUILD_VERSION").unwrap_or_default();
    // Numbers only: 1.2.0-beta.1 is 1.2.0 there
    let mut numbers = version.split(['-', '+']).next().unwrap_or_default().split('.').map(|n| n.parse::<u64>().unwrap_or(0));
    let mut next = || numbers.next().unwrap_or(0);
    let packed = next() << 48 | next() << 32 | next() << 16;
    let mut details = winresource::WindowsResource::new();
    details
        .set("ProductName", "KopiaLens")
        .set("FileDescription", "KopiaLens server")
        .set("ProductVersion", &version)
        .set("FileVersion", &version)
        .set_version_info(winresource::VersionInfo::FILEVERSION, packed)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed);
    if Path::new(ICON).is_file() {
        details.set_icon(ICON);
    }
    if let Err(e) = details.compile() {
        println!("cargo:warning=the program has no icon and no details: {e}");
    }
}
