use url::{Host, Url};

const MAX_URL_BYTES: usize = 8192;
const MAX_ORIGIN_BYTES: usize = 512;

/// A canonical HTTPS origin for matching credentials. It carries no path,
/// user info, query or fragment; it is not proof of a page's identity.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SiteOrigin(String);

impl SiteOrigin {
    /// Returns only an unambiguous HTTPS origin. Input may be a full URL.
    pub fn parse(input: &str) -> Option<Self> {
        if input.len() > MAX_URL_BYTES
            || input.contains('\\')
            || input.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return None;
        }
        let (scheme, rest) = input.split_once("://")?;
        if !scheme.eq_ignore_ascii_case("https") {
            return None;
        }
        let authority = rest.split(['/', '?', '#']).next()?;
        // WHATWG URL tolerates fixed-up separators and empty userinfo/port
        // syntax. Do not silently attach passwords to those spellings.
        if authority.is_empty() || authority.contains(['@', '%']) || authority.ends_with(':') {
            return None;
        }

        let parsed = Url::parse(input).ok()?;
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return None;
        }
        match parsed.host()? {
            Host::Domain(domain) if domain.ends_with('.') => return None,
            Host::Ipv4(address) => {
                let supplied = authority.split(':').next()?;
                if supplied != address.to_string() {
                    return None;
                }
            }
            _ => {}
        }
        let origin = parsed.origin().ascii_serialization();
        (origin.len() <= MAX_ORIGIN_BYTES).then_some(Self(origin))
    }

    /// The stable canonical value to store and show in trusted browser chrome.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Checks the complete HTTPS tuple, including the port.
    pub fn matches_url(&self, input: &str) -> bool {
        Self::parse(input).is_some_and(|candidate| candidate == *self)
    }
}
