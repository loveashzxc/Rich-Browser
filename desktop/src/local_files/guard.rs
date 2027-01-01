//! Keeps an opened document from sending anything out. Every layer is always on;
//! a document opens only after all of them are in place. `exits.rs` tries each way
//! out against these same values.
use std::{fs, io, path::Path};

/// How the document's own browser process starts. CSP stops neither WebRTC nor
/// preloaded pages, so the process itself gets a proxy that answers nobody, no
/// name lookup and no UDP past the proxy.
pub(super) struct Launch {
    pub arguments: &'static str,
    /// The profile setting behind the WebRTC argument: the argument was renamed once.
    pub preferences: &'static str,
}
pub(super) const LAUNCH: Launch = Launch {
    arguments: "--webrtc-ip-handling-policy=disable_non_proxied_udp \
        --proxy-server=http://127.0.0.1:9 --proxy-bypass-list=<-loopback> \
        --host-resolver-rules=\"MAP * ~NOTFOUND\"",
    preferences: r#"{"webrtc":{"ip_handling_policy":"disable_non_proxied_udp","multiple_routes_enabled":false,"nonproxied_udp_enabled":false}}"#,
};
impl Launch {
    /// Writes the setting into a profile no browser has started on yet.
    pub fn prepare(&self, profile: &Path) -> io::Result<()> {
        let folder = profile.join("EBWebView").join("Default");
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("Preferences"), self.preferences)
    }
}

/// Runs before any script of the page, in its frames too. It does not depend on
/// the arguments above, which an updated WebView2 may stop knowing.
const NO_WEBRTC: &str =
    "for(const n of['RTCPeerConnection','webkitRTCPeerConnection','RTCDataChannel'])\
    Object.defineProperty(window,n,{value:undefined,writable:false,configurable:false})";
/// Only a page with files beside it has something to carry out in a drag.
const NO_DRAG: &str = "window.addEventListener('dragstart',e=>e.preventDefault(),true)";
/// Without an origin the page's storage throws, and a page that reads it on its
/// first line stays white. This stand-in is empty, ends with the page and reaches
/// nothing outside it.
const MEMORY: &str = "for(const n of ['localStorage','sessionStorage']){\
    const d=Object.create(null),has=k=>Object.hasOwn(d,k),api={\
    getItem:k=>has(k)?d[k]:null,setItem(k,v){d[k]=`${v}`},removeItem(k){delete d[k]},\
    clear(){for(const k of Object.keys(d))delete d[k]},key:i=>Object.keys(d)[i]??null,\
    get length(){return Object.keys(d).length}};\
    Object.defineProperty(window,n,{configurable:true,enumerable:true,value:new Proxy(d,{\
    get:(_,k)=>k in api?api[k]:d[k],set:(_,k,v)=>(d[k]=`${v}`,true)})})}";
pub(super) fn scripts(granted: bool) -> &'static [&'static str] {
    if granted {
        &[NO_WEBRTC, NO_DRAG, MEMORY]
    } else {
        &[NO_WEBRTC]
    }
}

/// The document's response headers. `site` is its own origin, `base` its folder.
pub(super) fn headers(mime: &str, site: &str, base: &str, granted: bool) -> String {
    let policy = if mime == "text/html" {
        // Without an origin of its own a page can show a file beside it, not read it.
        let sandbox = if granted {
            "; sandbox allow-scripts allow-popups"
        } else {
            ""
        };
        // `blob:` is a picture the page made itself: it holds what the page already has.
        format!(
            "default-src 'none'; script-src 'unsafe-inline' {base}; \
             style-src 'unsafe-inline' {base}; img-src data: blob: {base}; font-src data: {base}; \
             connect-src 'none'; frame-src 'none'; worker-src 'none'; object-src 'none'; \
             manifest-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; \
             report-uri {site}/report{sandbox}"
        )
    } else {
        "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
         img-src data:; font-src data:; frame-ancestors 'none'; base-uri 'none'; \
         form-action 'none'; object-src 'none'"
            .into()
    };
    format!(
        "Content-Type: {mime}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\nPermissions-Policy: {NO_DEVICES}\r\n\
         Content-Security-Policy: {policy}"
    )
}
/// Asked through a page script, these would otherwise bring up Windows' own windows.
const NO_DEVICES: &str =
    "bluetooth=(), camera=(), clipboard-read=(), clipboard-write=(), display-capture=(), \
    geolocation=(), hid=(), idle-detection=(), local-fonts=(), microphone=(), midi=(), \
    payment=(), publickey-credentials-get=(), screen-wake-lock=(), serial=(), \
    storage-access=(), usb=(), window-management=()";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_page_with_files_beside_it_has_no_origin_and_one_exact_source() {
        let (site, base) = ("https://ab.invalid", "https://ab.invalid/p/");
        let asked = headers("text/html", site, base, false);
        let granted = headers("text/html", site, base, true);
        assert!(!asked.contains("sandbox"));
        assert!(granted.ends_with("; sandbox allow-scripts allow-popups"));
        for closed in [
            "default-src",
            "connect-src",
            "frame-src",
            "worker-src",
            "object-src",
            "manifest-src",
            "base-uri",
            "form-action",
            "frame-ancestors",
        ] {
            for page in [&asked, &granted] {
                assert!(page.contains(&format!("{closed} 'none'")), "{closed}");
            }
        }
        assert!(!granted.contains("https:;") && !granted.contains(".invalid;"));
        for mime in ["application/pdf", "image/svg+xml"] {
            assert!(!headers(mime, site, base, true).contains(".invalid"));
        }
    }
    #[test]
    fn a_profile_that_cannot_take_the_setting_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        LAUNCH.prepare(folder.path()).unwrap();
        let written = fs::read(folder.path().join("EBWebView/Default/Preferences")).unwrap();
        assert!(serde_json::from_slice::<serde_json::Value>(&written).is_ok());
        let blocked = tempfile::tempdir().unwrap();
        fs::write(blocked.path().join("EBWebView"), "a file").unwrap();
        assert!(LAUNCH.prepare(blocked.path()).is_err());
    }
}
