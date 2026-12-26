//! Optional Windows resource embedding (icon + version info).
//!
//! Strictly avoids embedding any `RT_MANIFEST` because `gpui-0.3.0` already embeds
//! `1 RT_MANIFEST` on Windows, and duplicating it causes MSVC `CVT1100`.

#[cfg(target_os = "windows")]
fn main() {
    use std::path::Path;

    let rc_path = Path::new("../../packaging/windows/app.rc");
    let icon_path = Path::new("../../packaging/assets/AppIcon.ico");
    println!("cargo:rerun-if-changed=locales");
    println!("cargo:rerun-if-changed=locales/zh-CN.yml");
    println!("cargo:rerun-if-changed=locales/en.yml");
    println!("cargo:rerun-if-changed={}", rc_path.display());
    if icon_path.exists() {
        println!("cargo:rerun-if-changed={}", icon_path.display());
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && rc_path.exists() {
        embed_resource::compile(rc_path, embed_resource::NONE)
            .manifest_optional()
            .expect("failed to compile Windows resource script");
    }
}

#[cfg(not(target_os = "windows"))]
fn main() {
    println!("cargo:rerun-if-changed=locales");
    println!("cargo:rerun-if-changed=locales/zh-CN.yml");
    println!("cargo:rerun-if-changed=locales/en.yml");
    println!("cargo:rerun-if-changed=../../packaging/windows/app.rc");
}
