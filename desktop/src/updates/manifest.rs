//! Signed, bounded release metadata. No field in a release chooses a host or path.
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Deserialize;

pub(super) const MAX_METADATA: usize = 64 * 1024;
pub(super) const MAX_BINARY: u64 = 512 * 1024 * 1024;
const DOMAIN: &[u8] = b"rich-update-v1\0";
pub(super) type Keys = [[u8; 32]; 2];

#[cfg(any(test, not(feature = "rich-update-qa")))]
pub(super) fn production_keys() -> Option<Keys> {
    keys(include_str!("keys.json"))
}

#[cfg(any(test, not(feature = "rich-update-qa")))]
fn keys(text: &str) -> Option<Keys> {
    let encoded: [String; 2] = serde_json::from_str(text).ok()?;
    let decode = |key: &str| -> Option<[u8; 32]> {
        let bytes: [u8; 32] = STANDARD.decode(key).ok()?.try_into().ok()?;
        (bytes != [0; 32]).then_some(bytes)
    };
    let pair = [decode(&encoded[0])?, decode(&encoded[1])?];
    (pair[0] != pair[1]).then_some(pair)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    key: u8,
    signature: String,
}

#[derive(Clone, Debug, Deserialize, serde::Serialize, specta::Type)]
#[serde(deny_unknown_fields)]
pub(super) struct ReleaseNotes {
    pub ru: Vec<String>,
    pub en: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Release {
    product: String,
    channel: String,
    pub version: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
    published: u64,
    pub notes: ReleaseNotes,
}

pub(super) fn version(text: &str) -> Option<[u16; 3]> {
    let mut parts = text.split('.');
    let mut result = [0; 3];
    for part in &mut result {
        let value = parts.next()?;
        *part = value.parse().ok()?;
        if part.to_string() != value {
            return None;
        }
    }
    parts.next().is_none().then_some(result)
}

fn valid_notes(lines: &[String]) -> bool {
    (1..=6).contains(&lines.len())
        && lines.iter().all(|l| {
            !l.trim().is_empty()
                && l.chars().count() <= 180
                && !l.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
        })
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Invalid {
    Envelope,
    Signature,
    Payload,
}

/// Only the outer transport envelope may be decoded before verification.
pub(super) fn verify(raw: &[u8], keys: &Keys, current: &str) -> Result<Option<Release>, Invalid> {
    if raw.len() > MAX_METADATA {
        return Err(Invalid::Envelope);
    }
    let wire: Envelope = serde_json::from_slice(raw).map_err(|_| Invalid::Envelope)?;
    let key = match wire.key {
        1 => &keys[0],
        2 => &keys[1],
        _ => return Err(Invalid::Signature),
    };
    let data = STANDARD
        .decode(wire.payload)
        .map_err(|_| Invalid::Envelope)?;
    let signature = STANDARD
        .decode(wire.signature)
        .map_err(|_| Invalid::Signature)?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&[DOMAIN, &data].concat(), &signature)
        .map_err(|_| Invalid::Signature)?;

    let release: Release = serde_json::from_slice(&data).map_err(|_| Invalid::Payload)?;
    let offered = version(&release.version).ok_or(Invalid::Payload)?;
    if release.product != "app.richbrowser"
        || release.channel != "stable"
        || release.file != format!("RichBrowser-Setup-{}-unsigned.exe", release.version)
        || !(1..=MAX_BINARY).contains(&release.size)
        || release.sha256.len() != 64
        || !release
            .sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || release.published == 0
        || !valid_notes(&release.notes.ru)
        || !valid_notes(&release.notes.en)
    {
        return Err(Invalid::Payload);
    }
    Ok((offered > version(current).ok_or(Invalid::Payload)?).then_some(release))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::{json, Value};

    fn fixture() -> (Ed25519KeyPair, Keys) {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[31; 32]).unwrap();
        let other = Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap();
        let keys = [
            pair.public_key().as_ref().try_into().unwrap(),
            other.public_key().as_ref().try_into().unwrap(),
        ];
        (pair, keys)
    }
    fn payload() -> Value {
        json!({"product":"app.richbrowser","channel":"stable","version":"1.10.0","size":3,
            "file":"RichBrowser-Setup-1.10.0-unsigned.exe","sha256":"a".repeat(64),"published":123,
            "notes":{"en":["New release"],"ru":["Новая версия"]}})
    }
    fn sign(data: &[u8], key: &Ed25519KeyPair, slot: u8) -> Value {
        let sig = key.sign(&[DOMAIN, data].concat());
        json!({"payload":STANDARD.encode(data),"key":slot,"signature":STANDARD.encode(sig.as_ref())})
    }
    #[test]
    fn updates_need_two_different_release_keys() {
        let embedded = production_keys().expect("release keys");
        let text = |a: &[u8], b: &[u8]| json!([STANDARD.encode(a), STANDARD.encode(b)]).to_string();
        let [first, second] = embedded;
        assert_eq!(keys(&text(&first, &second)), Some(embedded));
        for off in [
            "[null, null]".to_owned(),
            "[]".to_owned(),
            text(&first, &first),
            text(&first, &[0; 32]),
            text(&first, &second[1..]),
        ] {
            assert_eq!(keys(&off), None, "{off}");
        }
    }
    #[test]
    fn both_slots_accept_newer_releases_and_test_keys_are_not_production_keys() {
        let (key, keys) = fixture();
        assert!(!production_keys().unwrap().iter().any(|k| keys.contains(k)));
        let wire = sign(payload().to_string().as_bytes(), &key, 1).to_string();
        assert!(verify(wire.as_bytes(), &keys, "1.9.9").unwrap().is_some());
        for v in ["1.10.0", "2.0.0"] {
            assert!(verify(wire.as_bytes(), &keys, v).unwrap().is_none())
        }
        let backup = Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap();
        let wire = sign(payload().to_string().as_bytes(), &backup, 2).to_string();
        assert!(verify(wire.as_bytes(), &keys, "1.6.0").unwrap().is_some());
    }
    #[test]
    fn signature_precedes_json_and_binds_the_exact_payload_to_a_slot() {
        let (key, keys) = fixture();
        let check = |v: &Value| verify(v.to_string().as_bytes(), &keys, "1.6.0").unwrap_err();
        let mut wire = sign(b"bad json", &key, 1);
        assert_eq!(check(&wire), Invalid::Payload);
        wire["payload"] = json!(STANDARD.encode(b"other bad json"));
        assert_eq!(check(&wire), Invalid::Signature);
        for slot in [0, 2, 3] {
            assert_eq!(check(&sign(b"bad", &key, slot)), Invalid::Signature)
        }
        let mut wire = sign(payload().to_string().as_bytes(), &key, 1);
        wire["signature"] = json!(STANDARD.encode([1; 64]));
        assert_eq!(check(&wire), Invalid::Signature);
        wire["url"] = json!("https://example.test");
        assert_eq!(check(&wire), Invalid::Envelope);
        assert_eq!(
            verify(&vec![0; MAX_METADATA + 1], &keys, "1.6.0").unwrap_err(),
            Invalid::Envelope
        );
    }
    #[test]
    fn a_valid_signature_does_not_authorize_another_product_or_arbitrary_paths() {
        let (key, keys) = fixture();
        for (field, val) in [
            ("product", json!("other")),
            ("channel", json!("beta")),
            ("file", json!("../x.exe")),
            ("version", json!("1.10.0-rc")),
            ("version", json!("1.010.0")),
            ("size", json!(0)),
            ("size", json!(MAX_BINARY + 1)),
            ("url", json!("http://example.test")),
            ("sha256", json!("x".repeat(64))),
            ("published", json!(0)),
            ("notes", json!({"en":["a"],"ru":["\u{202e}"],"extra":1})),
        ] {
            let mut p = payload();
            p[field] = val;
            let wire = sign(p.to_string().as_bytes(), &key, 1).to_string();
            assert_eq!(
                verify(wire.as_bytes(), &keys, "1.6.0").unwrap_err(),
                Invalid::Payload,
                "{field}"
            );
        }
    }
}
