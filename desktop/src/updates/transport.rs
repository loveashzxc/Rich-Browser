//! GitHub release assets only. Redirects never inherit cookies or a referrer.
use super::manifest::{self, Keys, Release, MAX_METADATA};
use reqwest::{header::LOCATION, redirect::Policy, Client, Response, StatusCode, Url};
use std::time::Duration;

const GITHUB: &str = "https://github.com/loveashzxc/Rich-Browser/releases";
#[cfg(not(feature = "rich-update-qa"))]
const ROOT: &str = GITHUB;
#[cfg(feature = "rich-update-qa")]
const ROOT: &str = "http://127.0.0.1:18742/releases";
const META: &str = "rich-update.json";

fn destination(base: &Url, location: &str, hop: u8) -> Option<Url> {
    let next = base.join(location).ok()?;
    if hop >= 3
        || next.scheme() != "https"
        || !next.username().is_empty()
        || next.password().is_some()
        || next.port().is_some()
        || next.fragment().is_some()
    {
        return None;
    }
    // GitHub resolves /latest to this repository's numbered tag first.
    if next.host_str() == Some("release-assets.githubusercontent.com") {
        return Some(next);
    }
    if hop != 0 || base.as_str() != format!("{GITHUB}/latest/download/{META}") {
        return None;
    }
    let tag = next
        .as_str()
        .strip_prefix(&format!("{GITHUB}/download/rich-v"))?
        .strip_suffix(&format!("/{META}"))?;
    manifest::version(tag)?;
    Some(next)
}

async fn get(address: String) -> Result<Option<Response>, ()> {
    fetch(address, cfg!(feature = "rich-update-qa")).await
}

/// Fixed, versioned release assets. No test origin, even in an update QA build.
pub(crate) async fn language_asset(name: &str) -> Result<Response, ()> {
    if name.is_empty()
        || !name.ends_with(".bin")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
    {
        return Err(());
    }
    fetch(
        format!("{GITHUB}/download/translate-models-v1/{name}"),
        false,
    )
    .await?
    .ok_or(())
}

async fn fetch(address: String, local_test: bool) -> Result<Option<Response>, ()> {
    let builder = Client::builder();
    let builder = if local_test && cfg!(feature = "rich-update-qa") {
        builder.no_proxy()
    } else {
        builder.https_only(true)
    };
    let client = builder
        .referer(false)
        .user_agent("Rich Browser")
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(1800))
        .build()
        .map_err(|_| ())?;
    let mut url = Url::parse(&address).map_err(|_| ())?;
    for hop in 0..=3 {
        let response = client.get(url.clone()).send().await.map_err(|_| ())?;
        match response.status() {
            StatusCode::OK => return Ok(Some(response)),
            StatusCode::NOT_FOUND => return Ok(None),
            status if status.is_redirection() && !local_test => {
                let location = response
                    .headers()
                    .get(LOCATION)
                    .ok_or(())?
                    .to_str()
                    .map_err(|_| ())?;
                url = destination(&url, location, hop).ok_or(())?;
            }
            _ => return Err(()),
        }
    }
    Err(())
}

pub(super) async fn check(keys: &Keys) -> Result<Option<Release>, ()> {
    let Some(mut response) = get(format!("{ROOT}/latest/download/{META}")).await? else {
        return Ok(None);
    };
    if response
        .content_length()
        .is_some_and(|len| len > MAX_METADATA as u64)
    {
        return Err(());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if chunk.len() > MAX_METADATA - bytes.len() {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    manifest::verify(&bytes, keys, env!("CARGO_PKG_VERSION")).map_err(|_| ())
}

pub(super) async fn binary(release: &Release) -> Result<Response, ()> {
    get(format!(
        "{ROOT}/download/rich-v{}/{}",
        release.version, release.file
    ))
    .await?
    .ok_or(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(feature = "rich-update-qa"))]
    #[test]
    fn normal_build_has_no_test_origin_or_test_identity() {
        assert_eq!(ROOT, "https://github.com/loveashzxc/Rich-Browser/releases");
        assert!(super::super::runtime::keys_for("app.richbrowser.nightcheck").is_none());
        assert_eq!(
            super::super::runtime::keys_for("app.richbrowser"),
            manifest::production_keys()
        );
    }
    #[cfg(feature = "rich-update-qa")]
    #[test]
    fn test_configuration_cannot_activate_in_the_product() {
        assert_eq!(ROOT, "http://127.0.0.1:18742/releases");
        assert!(super::super::runtime::keys_for("app.richbrowser").is_none());
        assert!(super::super::runtime::keys_for("app.richbrowser.nightcheck").is_some());
    }
    #[test]
    fn only_the_same_tagged_metadata_then_the_exact_https_asset_host() {
        let latest = Url::parse(&format!("{GITHUB}/latest/download/{META}")).unwrap();
        let tag = format!("{GITHUB}/download/rich-v1.7.0/{META}");
        let tagged = destination(&latest, &tag, 0).unwrap();
        let asset = "https://release-assets.githubusercontent.com/file?ticket=1";
        let cdn = destination(&tagged, asset, 1).unwrap();
        assert!(destination(&cdn, asset, 2).is_some());
        assert!(destination(&cdn, asset, 3).is_none());
        assert!(destination(&cdn, &tag, 1).is_none());
        for url in [
            "http://release-assets.githubusercontent.com/file",
            "https://release-assets.githubusercontent.com.bad.test/file",
            "https://release-assets.githubusercontent.com:8080/file",
            "https://bad@release-assets.githubusercontent.com/file",
            "https://github.com/other/Rich-Browser/releases/download/rich-v1.7.0/rich-update.json",
            "https://github.com/loveashzxc/Rich-Browser/releases/download/rich-v1.7.0/other",
            "http://127.0.0.1:1234/",
        ] {
            assert!(destination(&latest, url, 0).is_none(), "{url}")
        }
    }
}
