//! A few of the Rich account's own values, sealed to this Windows user. The
//! prefix keeps them apart from everything the password manager seals.
use super::{dpapi, StoreError};
use zeroize::Zeroizing;

fn scope(name: &str) -> Vec<u8> {
    format!("rich-account kept v1 {name}").into_bytes()
}

/// Seals a value under `name`.
pub fn keep(name: &str, secret: &[u8]) -> Result<Vec<u8>, StoreError> {
    dpapi::seal(secret, &scope(name))
}

/// Opens what [`keep`] sealed under the same name.
pub fn kept(name: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, StoreError> {
    dpapi::unseal(sealed, &scope(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_value_comes_back_only_under_its_name() {
        let sealed = keep("key", b"value").unwrap();
        assert_eq!(kept("key", &sealed).unwrap().as_slice(), b"value");
        assert!(kept("refresh", &sealed).is_err());
    }
}
