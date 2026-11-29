fn main() {
    // The app's own commands are scoped like a plugin's (security review
    // SH-14): each needs an `allow-<command>` permission in
    // `capabilities/default.json`. Keep this list in step with
    // `generate_handler!` in src/lib.rs.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "api",
            "api_upload",
            "api_download",
            "save_for_viewer",
            "save_manual",
        ]),
    ))
    .expect("failed to run the Tauri build script")
}
