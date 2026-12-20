//! Tests use only reserved synthetic origins.
use zephium_credentials::passwords::SiteOrigin;

#[test]
fn portal_pages_share_only_their_https_origin() {
    let portal = SiteOrigin::parse("https://portal.example/login?campaign=summer#signin").unwrap();
    assert_eq!(portal.as_str(), "https://portal.example");
    for url in [
        "https://portal.example/",
        "https://PORTAL.EXAMPLE:443/auth/complete",
    ] {
        assert!(portal.matches_url(url), "same origin omitted: {url}");
    }
}

#[test]
fn different_scheme_domain_subdomain_and_port_never_match() {
    let portal = SiteOrigin::parse("https://portal.example:8443/login").unwrap();
    assert_eq!(portal.as_str(), "https://portal.example:8443");
    for url in [
        "http://portal.example:8443/login",
        "https://portal.example/login",
        "https://login.portal.example:8443/login",
        "https://portal.example.invalid:8443/login",
        "https://portal.example.:8443/login",
        "https://portal.example:9443/login",
    ] {
        assert!(!portal.matches_url(url), "cross-origin URL admitted: {url}");
    }
}

#[test]
fn ambiguous_and_non_web_address_spellings_are_refused() {
    for url in [
        "https://demo@portal.example/login",
        "https://@portal.example/login",
        "https://portal.example@other.example/",
        "https://portal.example./",
        "https://portal.example:65536/",
        "http://portal.example/",
        "rich://settings/passwords",
        "https:/portal.example/",
        "https:///portal.example/",
        "https://portal.example\\@other.example/",
        "https://portal.\texample/",
        " https://portal.example/",
        "file:///C:/synthetic/login.html",
    ] {
        assert!(
            SiteOrigin::parse(url).is_none(),
            "ambiguous URL admitted: {url}"
        );
    }
}

#[test]
fn ipv6_and_internationalized_domains_use_the_canonical_tuple() {
    let loopback = SiteOrigin::parse("https://[::1]:443/account").unwrap();
    assert_eq!(loopback.as_str(), "https://[::1]");
    assert!(!loopback.matches_url("https://[::2]/account"));
    let localized = SiteOrigin::parse("https://b\u{00fc}cher.example/signin").unwrap();
    assert_eq!(localized.as_str(), "https://xn--bcher-kva.example");
    assert!(localized.matches_url("https://xn--bcher-kva.example/"));
}

#[test]
fn excessively_long_navigation_input_is_rejected() {
    let url = format!("https://portal.example/{}", "a".repeat(9000));
    assert!(SiteOrigin::parse(&url).is_none());
}
