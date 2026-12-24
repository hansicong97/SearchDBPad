fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "connect",
        "resources",
        "schema",
        "query",
        "cancel",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("failed to build the preview manifest");
}
