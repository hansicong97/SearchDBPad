//! Embed the existing native product icon and Cargo version using the
//! resource compiler of the selected Windows toolchain. No network access.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=resources/app.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let version = env!("CARGO_PKG_VERSION");
    let revision = env!("CARGO_PKG_VERSION_PRE")
        .rsplit('.')
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let numbers = format!(
        "{},{},{},{}",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
        revision
    );
    let flags = if env!("CARGO_PKG_VERSION_PRE").is_empty() {
        0
    } else {
        2
    };
    let caption = if cfg!(feature = "probe") {
        "SearchDBPad Native (test driver)"
    } else {
        "SearchDBPad Native"
    };
    fs::copy("resources/app.ico", out.join("app.ico")).expect("product icon");
    let script = format!(
        r#"
1 ICON "app.ico"
1 VERSIONINFO
 FILEVERSION {numbers}
 PRODUCTVERSION {numbers}
 FILEFLAGSMASK 0x3fL
 FILEFLAGS {flags}
 FILEOS 0x40004L
 FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "FileDescription", "{caption}\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "InternalName", "searchdbpad-gpui\0"
   VALUE "OriginalFilename", "searchdbpad-gpui.exe\0"
   VALUE "ProductName", "SearchDBPad Native\0"
   VALUE "ProductVersion", "{version}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#
    );
    fs::write(out.join("native.rc"), script).expect("write resource source");
    let (compiler, args, object) = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        (
            "rc.exe",
            vec!["/nologo", "/fo", "native.res", "native.rc"],
            "native.res",
        )
    } else {
        (
            "windres",
            vec![
                "--input-format=rc",
                "--output-format=coff",
                "native.rc",
                "native.o",
            ],
            "native.o",
        )
    };
    let status = Command::new(compiler)
        .args(args)
        .current_dir(&out)
        .status()
        .expect("Windows resource compiler");
    assert!(status.success(), "could not compile product resources");
    println!("cargo:rustc-link-arg={}", out.join(object).display());
}
