// SPDX-License-Identifier: GPL-3.0-only
fn main() {
    let mut attrs = tauri_build::Attributes::new();
    // Windows (MSVC): Das App-Manifest (Common Controls 6) per Linker statt als Ressource einbetten.
    // So bekommen es auch die Testprogramme von `cargo test`. Ohne Manifest brechen sie unter
    // Windows beim Start mit STATUS_ENTRYPOINT_NOT_FOUND ab. Inhalt wie bei tauri-build.
    let windows_msvc = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if windows_msvc {
        let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
        attrs = attrs.windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
    }
    tauri_build::try_build(attrs).expect("tauri-build");
}
