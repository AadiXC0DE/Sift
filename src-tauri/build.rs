fn main() {
    // Embed Google OAuth client id/secret at compile time (public for Desktop apps per Google docs).
    println!("cargo:rerun-if-env-changed=SIFT_GOOGLE_CLIENT_ID");
    println!("cargo:rerun-if-env-changed=SIFT_GOOGLE_CLIENT_SECRET");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return tauri_build::build();
    }
    // Tauri's dialogs need version 6 of the common controls, which Windows only
    // loads for an executable whose manifest asks for it. tauri-build adds that
    // manifest to the app alone, so test binaries failed to start. The linker
    // embeds it into every executable instead.
    let windows = tauri_build::WindowsAttributes::new_without_app_manifest();
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("failed to run tauri-build");
    let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("windows-app-manifest.xml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
}
