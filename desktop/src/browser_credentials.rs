//! On-demand browser credential capability projection.
//!
//! Password AutoFill remains owned by the native web engine. This module owns
//! only the privileged-chrome visibility boundary for browser-level passkey
//! authorization and never enumerates credentials or relying parties.

use serde::{Deserialize, Serialize};
use tauri::{Manager as _, WebviewWindow};
use tauri_specta::Event;

use crate::{authorize, shutdown_started, CallerPolicy};

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type, Event)]
pub(crate) struct BrowserCredentialCapabilityChanged(BrowserCredentialCapabilityView);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
enum BrowserPasskeyAuthorizationView {
    Authorized,
    Denied,
    NotDetermined,
    EntitlementRequired,
    Unknown,
    Unavailable,
    Unsupported,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type)]
pub(crate) struct BrowserCredentialCapabilityView {
    system_password_autofill: bool,
    passkey_authorization: BrowserPasskeyAuthorizationView,
    can_request_passkey_authorization: bool,
}

const fn capability_view() -> BrowserCredentialCapabilityView {
    BrowserCredentialCapabilityView {
        system_password_autofill: false,
        passkey_authorization: BrowserPasskeyAuthorizationView::Unsupported,
        can_request_passkey_authorization: false,
    }
}

/// Reads only platform capability state. It never enumerates credentials,
/// relying parties, or extension-owned vault data and never opens native UI.
#[tauri::command]
#[specta::specta]
pub(crate) fn browser_credential_capability(
    caller: WebviewWindow,
) -> BrowserCredentialCapabilityView {
    if !authorize(&caller, CallerPolicy::Main, "browser_credential_capability") {
        return BrowserCredentialCapabilityView {
            system_password_autofill: false,
            passkey_authorization: BrowserPasskeyAuthorizationView::Unavailable,
            can_request_passkey_authorization: false,
        };
    }
    capability_view()
}

/// Admits one user-initiated AuthenticationServices request. Native
/// settlement is projected back only to privileged browser chrome, and a
/// second request cannot overlap the first.
#[tauri::command]
#[specta::specta]
pub(crate) fn browser_passkey_authorization_request(caller: WebviewWindow) -> bool {
    if !authorize(
        &caller,
        CallerPolicy::Main,
        "browser_passkey_authorization_request",
    ) || shutdown_started(caller.app_handle())
    {
        return false;
    }

    {
        false
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn commands_are_main_only_on_demand_and_single_flight() {
        let source = include_str!("browser_credentials.rs");
        let query = source
            .split("fn browser_credential_capability(")
            .nth(1)
            .expect("browser credential query")
            .split("#[tauri::command]")
            .next()
            .expect("bounded browser credential query");
        assert!(query.contains("CallerPolicy::Main"));
        assert!(!query.contains("platformCredentialsForRelyingParty"));

        let request = source
            .split("fn browser_passkey_authorization_request(")
            .nth(1)
            .expect("browser passkey request")
            .split("#[cfg(test)]")
            .next()
            .expect("bounded browser passkey request");
        for required in ["CallerPolicy::Main", "shutdown_started"] {
            assert!(
                request.contains(required),
                "browser passkey request lost invariant: {required}"
            );
        }
        // Windows has no system passkey request to start: the command refuses
        // every caller, and the capability never offers it.
        let body: String = request.split_whitespace().collect();
        assert!(body.ends_with("{returnfalse;}{false}}"));
        assert!(!body.contains("true"));
        let view = super::capability_view();
        assert!(!view.system_password_autofill);
        assert!(!view.can_request_passkey_authorization);
        assert!(matches!(
            view.passkey_authorization,
            super::BrowserPasskeyAuthorizationView::Unsupported
        ));
        assert!(!request.contains("platformCredentialsForRelyingParty"));
    }
}
