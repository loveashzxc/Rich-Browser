use std::{env, error::Error, fs, io, path::Path};

use serde_json::Value;
use tauri_utils::platform::Target;

const MAIN_LABEL: &str = "main";
const DEVELOPMENT_IDENTIFIER: &str = "app.richbrowser.dev";
const PROTECTION_QA_PROFILE: &str = "protection-qa";
const PACKAGE_LICENSE: &str = "MPL-2.0 AND CC-BY-SA-3.0 AND GPL-3.0-only AND CC-BY-3.0";
const LEGAL_RESOURCES: [(&str, &str); 5] = [
    ("../LICENSE", "licenses/Zephium-MPL-2.0.txt"),
    (
        "../assets/blocker-seed/v1/LICENSE-CC-BY-SA-3.0.txt",
        "licenses/blocker/CC-BY-SA-3.0.txt",
    ),
    (
        "../assets/blocker-seed/v1/LICENSE-GPL-3.0.txt",
        "licenses/blocker/GPL-3.0.txt",
    ),
    (
        "../assets/blocker-seed/v1/LICENSE-CC-BY-3.0.txt",
        "licenses/blocker/CC-BY-3.0.txt",
    ),
    (
        "../assets/blocker-seed/v1/NOTICE",
        "licenses/blocker/NOTICE.txt",
    ),
];

fn main() {
    assert_eq!(
        env::var("TARGET").as_deref(),
        Ok("x86_64-pc-windows-msvc"),
        "Rich Browser requires Windows x64 MSVC"
    );
    record_source_revision();
    if let Err(error) = validate_privileged_window_ownership() {
        eprintln!("Tauri privileged-window ownership check failed: {error}");
        std::process::exit(1);
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // Tauri's default manifest is this Common Controls dependency, but its
        // resource library only reaches bin targets. Emit it through the linker
        // for standalone unit tests too, without embedding a duplicate in bins.
        tauri_build::try_build(
            tauri_build::Attributes::new()
                .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest()),
        )
        .expect("Tauri Windows build configuration");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'");
        // The segment heap gives freed memory back to the system; the default
        // heap keeps whatever a burst such as a filter-list update committed.
        let heap = Path::new(env!("CARGO_MANIFEST_DIR")).join("segment-heap.manifest");
        println!("cargo:rerun-if-changed={}", heap.display());
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", heap.display());
    } else {
        tauri_build::build();
    }
}

fn record_source_revision() {
    let git = |args: &[&str]| std::process::Command::new("git").args(args).output().ok();
    let revision = git(&["rev-parse", "HEAD"])
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|revision| revision.trim().to_owned())
        .filter(|revision| {
            revision.len() == 40 && revision.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        .unwrap_or_else(|| "unknown".into());
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
        .filter(|output| output.status.success())
        .map(|output| !output.stdout.is_empty());
    println!(
        "cargo:rustc-env=ZEPHIUM_BUILD_REVISION={revision}{}",
        match dirty {
            Some(true) => "+dirty",
            Some(false) => "",
            None => "+state-unknown",
        }
    );
    for name in ["HEAD", "index"] {
        if let Some(path) = git(&["rev-parse", "--git-path", name])
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
        {
            println!("cargo:rerun-if-changed={}", path.trim());
        }
    }
    if let Some(reference) = git(&["symbolic-ref", "-q", "HEAD"])
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
    {
        if let Some(path) = git(&["rev-parse", "--git-path", reference.trim()])
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
        {
            println!("cargo:rerun-if-changed={}", path.trim());
        }
    }
}

fn validate_privileged_window_ownership() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-env-changed=TAURI_CONFIG");
    let root = env::current_dir()?;
    for name in ["tauri.conf.json", "tauri.windows.conf.json"] {
        // Register absent platform overlays too: adding one must immediately
        // rerun this guard instead of reusing a previously successful build.
        println!("cargo:rerun-if-changed={}", root.join(name).display());
    }
    for (source, _) in LEGAL_RESOURCES {
        println!("cargo:rerun-if-changed={}", root.join(source).display());
    }
    let config_override = match env::var("TAURI_CONFIG") {
        Ok(raw) => Some(serde_json::from_str::<Value>(&raw)?),
        Err(env::VarError::NotPresent) => None,
        Err(error) => return Err(Box::new(error)),
    };
    let adblock_qa = env::var_os("CARGO_FEATURE_ADBLOCK_QA").is_some();
    if adblock_qa && env::var("OPT_LEVEL").as_deref() == Ok("0") {
        return Err("protection QA must be optimized: set CARGO_PROFILE_DEV_OPT_LEVEL=2".into());
    }
    let protection_qa_profile = cargo_profile_name().as_deref() == Some(PROTECTION_QA_PROFILE);
    println!("cargo:rustc-check-cfg=cfg(zephium_protection_qa_profile)");
    if protection_qa_profile {
        if !adblock_qa {
            return Err("the protection-qa profile builds only the protection QA app".into());
        }
        println!("cargo:rustc-cfg=zephium_protection_qa_profile");
    }
    let resource_ui_qa = env::var_os("CARGO_FEATURE_RESOURCE_UI_QA").is_some();
    let work_integration_qa = env::var_os("CARGO_FEATURE_WORK_INTEGRATION_QA").is_some();
    let file_workflows_qa = env::var_os("CARGO_FEATURE_FILE_WORKFLOWS_QA").is_some();
    let isolated_ui_qa = resource_ui_qa || work_integration_qa || file_workflows_qa;
    let development_identity = config_override
        .as_ref()
        .and_then(|config| config.get("identifier"))
        .and_then(Value::as_str)
        == Some(DEVELOPMENT_IDENTIFIER);
    if development_identity && env::var("PROFILE").as_deref() != Ok("debug") {
        return Err("the development identity is for debug builds only".into());
    }
    let webext_qa = env::var_os("CARGO_FEATURE_WEBEXT_QA").is_some();
    if webext_qa {
        let config = config_override
            .as_ref()
            .ok_or("the extensions QA app requires its isolated configuration override")?;
        if config.get("identifier").and_then(Value::as_str) != Some("app.zephium.webext-qa")
            || config.get("productName").and_then(Value::as_str) != Some("Zephium Extensions QA")
        {
            return Err("the extensions QA app must use its exact isolated identity".into());
        }
    }
    if [
        resource_ui_qa,
        work_integration_qa,
        file_workflows_qa,
        adblock_qa,
        webext_qa,
    ]
    .into_iter()
    .filter(|enabled| *enabled)
    .count()
        > 1
    {
        return Err("product QA identities are mutually exclusive".into());
    }
    if isolated_ui_qa || adblock_qa {
        let target = env::var("CARGO_CFG_TARGET_OS")?;
        let supported_target = (file_workflows_qa || adblock_qa) && target == "windows";
        if !supported_target
            || (env::var("PROFILE").as_deref() != Ok("debug") && !protection_qa_profile)
        {
            return Err("product UI QA requires an isolated supported-platform debug build".into());
        }
        let (qa_id, qa_name) = if adblock_qa {
            ("app.zephium.protection-qa", "Zephium Protection QA")
        } else if file_workflows_qa {
            (
                "app.zephium.files-integration-qa",
                "Zephium Files Integration QA",
            )
        } else if work_integration_qa {
            ("app.zephium.work-integration", "Zephium Work Integration")
        } else {
            ("app.zephium.resources-qa", "Zephium Resources QA")
        };
        let config = config_override
            .as_ref()
            .ok_or("product UI QA requires an explicit isolated configuration")?;
        if config.get("identifier").and_then(Value::as_str) != Some(qa_id)
            || config.get("productName").and_then(Value::as_str) != Some(qa_name)
            || config
                .pointer("/app/windows/0/title")
                .and_then(Value::as_str)
                != Some(qa_name)
            || config.pointer("/build/devUrl") != Some(&Value::Null)
        {
            return Err(
                "product UI QA requires its exact isolated identity and bundled frontend".into(),
            );
        }
    }
    {
        let target = Target::Windows;
        let (mut config, paths) = tauri_utils::config::parse::read_from(target, &root)?;
        for path in paths {
            println!("cargo:rerun-if-changed={}", path.display());
        }
        validate_target_window(target, "repository", &config)?;
        validate_legal_resources("repository", &config, &root)?;
        if let Some(config_override) = &config_override {
            // Keep this identical to tauri-build's TAURI_CONFIG merge order.
            json_patch::merge(&mut config, config_override);
            validate_target_window(target, "effective", &config)?;
            validate_legal_resources("effective", &config, &root)?;
        }
    }
    Ok(())
}

/// Cargo names only `debug` or `release` in `PROFILE`; a custom profile is
/// known by its output directory, `<target>/<profile>/build/<package>/out`.
fn cargo_profile_name() -> Option<String> {
    let out_dir = env::var_os("OUT_DIR")?;
    Path::new(&out_dir)
        .ancestors()
        .nth(3)?
        .file_name()?
        .to_str()
        .map(str::to_owned)
}

fn validate_legal_resources(source: &str, config: &Value, root: &Path) -> io::Result<()> {
    if config.pointer("/bundle/license").and_then(Value::as_str) != Some(PACKAGE_LICENSE) {
        return Err(io::Error::other(format!(
            "{source} configuration must declare package license `{PACKAGE_LICENSE}`"
        )));
    }
    let resources = config
        .pointer("/bundle/resources")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            io::Error::other(format!(
                "{source} configuration must package the application and blocker legal resources"
            ))
        })?;
    for (path, destination) in LEGAL_RESOURCES {
        if resources.get(path).and_then(Value::as_str) != Some(destination) {
            return Err(io::Error::other(format!(
                "{source} configuration must map legal resource `{path}` to `{destination}`"
            )));
        }
        let metadata = fs::symlink_metadata(root.join(path))?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(io::Error::other(format!(
                "legal resource `{path}` must be a regular non-symlink file"
            )));
        }
    }
    Ok(())
}

fn validate_target_window(target: Target, source: &str, config: &Value) -> io::Result<()> {
    let windows = config
        .pointer("/app/windows")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            io::Error::other(format!(
                "{target} {source} configuration has no app.windows array"
            ))
        })?;
    if windows.len() != 1 {
        return Err(io::Error::other(format!(
            "{target} {source} configuration must expose exactly one Rust-owned main window template"
        )));
    }
    let main = &windows[0];
    if main.get("label").and_then(Value::as_str) != Some(MAIN_LABEL) {
        return Err(io::Error::other(format!(
            "{target} {source} configuration must preserve the `{MAIN_LABEL}` window label"
        )));
    }
    if main.get("create").and_then(Value::as_bool) != Some(false) {
        return Err(io::Error::other(format!(
            "{target} {source} configuration must set app.windows[0].create=false; Rust exclusively owns privileged WebView construction"
        )));
    }
    Ok(())
}
