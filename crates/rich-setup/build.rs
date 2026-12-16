//! The window names the same product, version and folders as the installer it
//! carries: both read the browser's own Tauri configuration.

use std::path::{Path, PathBuf};

use serde_json::Value;

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness><longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware></windowsSettings></application>
</assembly>"#;

fn read(path: &Path) -> Value {
    println!("cargo:rerun-if-changed={}", path.display());
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn main() {
    println!("cargo:rerun-if-env-changed=RICH_SETUP_CONFIG");
    let desktop = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../desktop");
    let base = read(&desktop.join("tauri.conf.json"));
    // The same overlay `tauri build --config` takes, for a separate identity.
    let overlay = std::env::var_os("RICH_SETUP_CONFIG")
        .filter(|path| !path.is_empty())
        .map(|path| read(&PathBuf::from(path)));
    let setting = |pointer: &str| {
        overlay
            .as_ref()
            .and_then(|overlay| overlay.pointer(pointer))
            .or_else(|| base.pointer(pointer))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("the Tauri configuration has no {pointer}"))
            .to_owned()
    };
    let product = setting("/productName");
    let version = setting("/version");
    let publisher = setting("/bundle/publisher");
    let copyright = setting("/bundle/copyright");
    for (name, value) in [
        ("RICH_PRODUCT", &product),
        ("RICH_VERSION", &version),
        ("RICH_IDENTIFIER", &setting("/identifier")),
        ("RICH_PUBLISHER", &publisher),
        ("RICH_BINARY", &setting("/mainBinaryName")),
    ] {
        println!("cargo:rustc-env={name}={value}");
    }

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon = desktop.join("icons/icon.ico");
        println!("cargo:rerun-if-changed={}", icon.display());
        let mut resource = tauri_winres::WindowsResource::new();
        resource
            .set_icon(&icon.to_string_lossy())
            .set("ProductName", &product)
            .set("FileDescription", &product)
            .set("CompanyName", &publisher)
            .set("LegalCopyright", &copyright)
            .set("OriginalFilename", "RichBrowser-Setup.exe")
            .set("InternalName", "RichBrowser-Setup")
            .set("ProductVersion", &version)
            .set("FileVersion", &version)
            .set_manifest(MANIFEST);
        resource.compile().expect("Windows resources");
        // This program runs from Downloads: its own imports, too, must come
        // from the system folder and never from a file left beside it.
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        // A fresh Windows has the C runtime but not Visual C++'s own part of
        // it, so that part is linked in, as Tauri does for the browser.
        for library in [
            "libvcruntimed",
            "vcruntime",
            "vcruntimed",
            "libcmtd",
            "msvcrt",
            "msvcrtd",
            "libucrt",
            "libucrtd",
        ] {
            println!("cargo:rustc-link-arg-bins=/NODEFAULTLIB:{library}.lib");
        }
        for library in ["libcmt", "libvcruntime", "ucrt"] {
            println!("cargo:rustc-link-arg-bins=/DEFAULTLIB:{library}.lib");
        }
    }
}
