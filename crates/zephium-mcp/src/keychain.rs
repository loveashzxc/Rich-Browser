//! Connection secrets as login-Keychain generic passwords: one service per
//! profile and server, one account per secret (`bearer`, `oauth`,
//! `env.NAME`). Presence is answered from attributes, never by reading.
use std::sync::Arc;

use crate::oauth::TokenStore;

/// Content-free Keychain failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeychainError {
    Missing,
    Inaccessible,
}

/// Injectable boundary for connection secrets; tests provide an in-memory vault.
pub trait SecretVault {
    fn read(&self, profile: &str, server: &str, account: &str) -> Result<String, KeychainError>;
    fn write(
        &self,
        profile: &str,
        server: &str,
        account: &str,
        secret: &str,
    ) -> Result<(), KeychainError>;
    fn delete(&self, profile: &str, server: &str, account: &str) -> Result<(), KeychainError>;
    fn delete_server(&self, profile: &str, server: &str) -> Result<(), KeychainError>;
    /// Erases every account in this profile's exact service namespace.
    fn delete_profile(&self, _: &str) -> Result<(), KeychainError> {
        Err(KeychainError::Inaccessible)
    }
}

pub struct SystemVault;
impl SecretVault for SystemVault {
    fn read(&self, profile: &str, server: &str, account: &str) -> Result<String, KeychainError> {
        read(profile, server, account)
    }
    fn write(
        &self,
        profile: &str,
        server: &str,
        account: &str,
        secret: &str,
    ) -> Result<(), KeychainError> {
        write(profile, server, account, secret)
    }
    fn delete(&self, profile: &str, server: &str, account: &str) -> Result<(), KeychainError> {
        delete(profile, server, account)
    }
    fn delete_server(&self, profile: &str, server: &str) -> Result<(), KeychainError> {
        delete_server(profile, server)
    }
    fn delete_profile(&self, profile: &str) -> Result<(), KeychainError> {
        delete_profile(profile)
    }
}

fn service(profile: &str, server: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        let encode =
            |value: &str| -> String { value.bytes().map(|byte| format!("{byte:02x}")).collect() };
        format!(
            "app.zephium.connection.{}.{}",
            encode(profile),
            encode(server)
        )
    }
    #[cfg(not(target_os = "windows"))]
    format!("app.zephium.connection.{profile}.{server}")
}

/// Reads one secret. Blocking.
pub fn read(profile: &str, server: &str, account: &str) -> Result<String, KeychainError> {
    platform::read(&service(profile, server), account)
}
/// Stores one secret, replacing an earlier one. Blocking.
pub fn write(
    profile: &str,
    server: &str,
    account: &str,
    secret: &str,
) -> Result<(), KeychainError> {
    platform::write(&service(profile, server), account, secret)
}
/// Removes one secret; removing a missing one succeeds. Blocking.
pub fn delete(profile: &str, server: &str, account: &str) -> Result<(), KeychainError> {
    platform::delete(&service(profile, server), account)
}
/// Removes every secret for a server, including accounts from earlier configurations.
pub fn delete_server(profile: &str, server: &str) -> Result<(), KeychainError> {
    platform::delete_server(&service(profile, server))
}

const MAX_PROFILE_VAULT_ITEMS: usize = 8192;
const MAX_VAULT_INVENTORY_ITEMS: usize = 131_072;

fn bounded_namespace(
    prefix: &str,
    names: impl IntoIterator<Item = Result<String, KeychainError>>,
) -> Result<Vec<String>, KeychainError> {
    let mut matched = Vec::new();
    for (index, name) in names.into_iter().enumerate() {
        if index >= MAX_VAULT_INVENTORY_ITEMS {
            return Err(KeychainError::Inaccessible);
        }
        let name = name?;
        if name.starts_with(prefix) {
            if matched.len() >= MAX_PROFILE_VAULT_ITEMS {
                return Err(KeychainError::Inaccessible);
            }
            matched.push(name);
        }
    }
    Ok(matched)
}

fn erase_namespace(
    prefix: &str,
    mut inventory: impl FnMut() -> Result<Vec<String>, KeychainError>,
    mut erase: impl FnMut(&str) -> Result<(), KeychainError>,
) -> Result<(), KeychainError> {
    let names = bounded_namespace(prefix, inventory()?.into_iter().map(Ok))?;
    for name in &names {
        erase(name)?;
    }
    let remaining = bounded_namespace(prefix, inventory()?.into_iter().map(Ok))?;
    if !remaining.is_empty() {
        return Err(KeychainError::Inaccessible);
    }
    Ok(())
}

/// Removes all profile-scoped services, including secrets whose configuration
/// was already removed. Inventory reads attributes only, never secret values.
pub fn delete_profile(profile: &str) -> Result<(), KeychainError> {
    if profile.is_empty()
        || profile.len() > 64
        || !profile.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err(KeychainError::Inaccessible);
    }
    let prefix = service(profile, "");
    #[cfg(target_os = "windows")]
    {
        let _turn = zephium_credentials::turn().map_err(|_| KeychainError::Inaccessible)?;
        erase_namespace(
            &prefix,
            || zephium_credentials::list(&prefix).map_err(|_| KeychainError::Inaccessible),
            |name| zephium_credentials::delete(name).map_err(|_| KeychainError::Inaccessible),
        )
    }
    #[cfg(not(target_os = "windows"))]
    platform::delete_profile(&prefix)
}
/// Whether a secret exists, from its attributes only. Blocking.
pub fn present(profile: &str, server: &str, account: &str) -> bool {
    platform::present(&service(profile, server), account)
}

/// A server's OAuth credentials in the Keychain.
pub fn oauth_store(profile: &str, server: &str) -> Arc<dyn TokenStore> {
    Arc::new(OAuthItem {
        profile: profile.to_owned(),
        server: server.to_owned(),
    })
}

struct OAuthItem {
    profile: String,
    server: String,
}
impl TokenStore for OAuthItem {
    fn load(&self) -> Option<String> {
        read(&self.profile, &self.server, "oauth").ok()
    }
    fn save(&self, value: &str) -> bool {
        write(&self.profile, &self.server, "oauth", value).is_ok()
    }
    fn clear(&self) {
        let _ = delete(&self.profile, &self.server, "oauth");
    }
}

#[cfg(target_os = "windows")]
#[path = "keychain_windows.rs"]
mod platform;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    use super::KeychainError;
    pub(super) fn read(_: &str, _: &str) -> Result<String, KeychainError> {
        Err(KeychainError::Missing)
    }
    pub(super) fn write(_: &str, _: &str, _: &str) -> Result<(), KeychainError> {
        Err(KeychainError::Inaccessible)
    }
    pub(super) fn delete(_: &str, _: &str) -> Result<(), KeychainError> {
        Ok(())
    }
    pub(super) fn delete_server(_: &str) -> Result<(), KeychainError> {
        Ok(())
    }
    pub(super) fn delete_profile(_: &str) -> Result<(), KeychainError> {
        Err(KeychainError::Inaccessible)
    }
    pub(super) fn present(_: &str, _: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod profile_erasure_tests {
    use super::*;

    #[test]
    fn unrelated_items_do_not_consume_the_profile_inventory_bound() {
        let unrelated = MAX_PROFILE_VAULT_ITEMS + 1;
        let mut inventory = vec![service("profile2", "server"); unrelated];
        inventory.push(service("profile", "legacy"));
        let names = std::cell::RefCell::new(inventory);
        erase_namespace(
            &service("profile", ""),
            || Ok(names.borrow().clone()),
            |name| {
                names.borrow_mut().retain(|item| item != name);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(names.borrow().len(), unrelated);
        assert!(names
            .borrow()
            .iter()
            .all(|name| name == &service("profile2", "server")));
    }

    #[test]
    fn matching_accounts_are_bounded_before_any_deletion() {
        let prefix = service("profile", "");
        let item = service("profile", "server");
        assert_eq!(
            bounded_namespace(
                &prefix,
                std::iter::repeat_n(Ok(item.clone()), MAX_PROFILE_VAULT_ITEMS)
            )
            .unwrap()
            .len(),
            MAX_PROFILE_VAULT_ITEMS
        );
        assert_eq!(
            erase_namespace(
                &prefix,
                || Ok(vec![item.clone(); MAX_PROFILE_VAULT_ITEMS + 1]),
                |_| panic!("an overfull profile inventory cannot authorize deletion")
            ),
            Err(KeychainError::Inaccessible)
        );
    }

    #[test]
    fn total_inventory_safety_bound_cannot_hide_a_late_profile_item() {
        let prefix = service("profile", "");
        assert!(bounded_namespace(
            &prefix,
            std::iter::repeat_n(Ok("other.service".into()), MAX_VAULT_INVENTORY_ITEMS)
        )
        .unwrap()
        .is_empty());
        let mut names = vec!["other.service".into(); MAX_VAULT_INVENTORY_ITEMS];
        names.push(service("profile", "late"));
        assert_eq!(
            erase_namespace(
                &prefix,
                || Ok(names.clone()),
                |_| panic!("an incomplete inventory cannot authorize deletion")
            ),
            Err(KeychainError::Inaccessible)
        );
    }

    #[test]
    fn unreadable_inventory_attributes_fail_closed_even_after_a_match() {
        assert_eq!(
            bounded_namespace(
                &service("profile", ""),
                [
                    Ok(service("profile", "server")),
                    Err(KeychainError::Inaccessible),
                ]
            ),
            Err(KeychainError::Inaccessible)
        );
    }

    #[test]
    fn failed_verification_inventory_never_claims_erasure() {
        let scans = std::cell::Cell::new(0);
        assert_eq!(
            erase_namespace(
                &service("profile", ""),
                || {
                    scans.set(scans.get() + 1);
                    if scans.get() == 1 {
                        Ok(vec![service("profile", "server")])
                    } else {
                        Err(KeychainError::Inaccessible)
                    }
                },
                |_| Ok(())
            ),
            Err(KeychainError::Inaccessible)
        );
        assert_eq!(scans.get(), 2);
    }

    #[test]
    fn inventory_erases_vault_only_remnants_and_preserves_sibling_profiles() {
        let names = std::cell::RefCell::new(vec![
            service("profile", "orphan"),
            service("profile2", "server"),
            "other.service".into(),
        ]);
        let prefix = service("profile", "");
        erase_namespace(
            &prefix,
            || Ok(names.borrow().clone()),
            |name| {
                names.borrow_mut().retain(|item| item != name);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            *names.borrow(),
            [service("profile2", "server"), "other.service".into()]
        );
    }

    #[test]
    fn inventory_and_delete_failures_never_claim_erasure() {
        let prefix = service("profile", "");
        let item = service("profile", "orphan");
        assert_eq!(
            erase_namespace(
                &prefix,
                || Ok(vec![item.clone()]),
                |_| Err(KeychainError::Inaccessible)
            ),
            Err(KeychainError::Inaccessible)
        );
        assert_eq!(
            erase_namespace(&prefix, || Ok(vec![item.clone()]), |_| Ok(())),
            Err(KeychainError::Inaccessible)
        );
        assert_eq!(
            erase_namespace(
                &prefix,
                || Err(KeychainError::Inaccessible),
                |_| panic!("unknown inventory cannot authorize deletion")
            ),
            Err(KeychainError::Inaccessible)
        );
    }
}

#[cfg(all(test, target_os = "windows"))]
mod windows_targets {
    use super::service;

    #[test]
    fn profile_server_identity_is_unambiguous_and_case_preserving() {
        assert_ne!(service("a.b", "c"), service("a", "b.c"));
        assert_ne!(service("Profile", "server"), service("profile", "server"));
        assert_ne!(service("profile", "Server"), service("profile", "server"));
    }
}
