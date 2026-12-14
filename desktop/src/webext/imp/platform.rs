use std::path::Path;
use zephium_webext::prepare;

#[cfg(target_os = "windows")]
pub(super) fn compat_revision(access: &super::Access) -> String {
    zephium_webext::windows::access_revision(match access {
        super::Access::All => None,
        super::Access::Sites { sites } => Some(sites),
        super::Access::Click => Some(&[]),
    })
}

pub(super) fn prepare_package(
    dir: &Path,
    access: &super::Access,
) -> Result<prepare::PrepareReport, String> {
    #[cfg(target_os = "windows")]
    {
        let sites = match access {
            super::Access::All => None,
            super::Access::Sites { sites } => Some(sites.as_slice()),
            super::Access::Click => {
                return Err("On click site access is not available on Windows yet.".into())
            }
        };
        zephium_webext::windows::prepare(dir, sites)?;
        Ok(prepare::PrepareReport::default())
    }
}

pub(super) fn record_signed_key(dir: &Path, key: &[u8]) -> Result<(), String> {
    use base64::Engine as _;
    let path = dir.join("manifest.json");
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    manifest["key"] = base64::engine::general_purpose::STANDARD.encode(key).into();
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
