# Security Policy

Rich Browser treats security as the top priority. A browser is a hostile environment by nature, and we'd rather hear about a problem privately than read about it publicly.

## Supported versions

Only the latest release receives security fixes.

| Version | Supported |
| --- | --- |
| Latest release | Yes |
| Anything older | No |

## Local secrets and browser data

Rich Browser stores provider API keys and MCP connection
secrets (including OAuth tokens and environment values marked secret) in Windows
Credential Manager, an OS-managed vault, not plaintext settings files. Credential Manager is scoped to the Windows user,
not to the Rich Browser executable; it does not exclude malicious processes running
as that user.

On Windows, WebView2 owns cookies and site storage beneath
`%APPDATA%\app.richbrowser\web-content\profiles\<id>\EBWebView` (the development
identity and Work stores use separate directories). Rich Browser restricts its profile
root and individual profile-directory DACLs to the current user and SYSTEM before
admitting them, refusing access if restriction fails. The inheritable permissions also
apply to new children and Windows propagates them to existing inheriting children;
explicit or protected child ACLs are not reset. This is filesystem access control,
not encryption or protection against other processes running as the same user.

Each profile chooses who keeps its website passwords. With WebView2, the default
for existing profiles, WebView2's own password autosave and autofill are on in
ordinary tabs and keep what they save in the profile's WebView2 data. With Rich
Browser, WebView2's password autosave is off in the profile's tabs, and its logins
are in a separate encrypted vault whose key Windows protects for the current user
(DPAPI). Rich Browser never reads or deletes what WebView2 saved earlier. Neither
manager works in private tabs, in pages an agent controls or in the browser's own
interface.

The Rich Browser vault fills a login only when the person picks it, only in the top
document of the exact HTTPS origin it was saved for, and never submits the form.
Showing, copying, filling, changing or deleting a saved login asks Windows Hello
each time. This guards against someone at an unlocked computer. It does not guard
against malicious software running as the same Windows user, and a filled password
is readable by the page it was filled into. A copied password is marked to stay out
of the clipboard history and cloud clipboard and is cleared after 45 seconds or when
the browser closes; other programs can read it until then, and a crash leaves it
there.

WebView2 owns its cookie encryption and keys; Rich Browser adds no app-bound layer.
The pinned SDK exposes no supported app-bound encryption or custom storage-key
hook. DPAPI-wrapped cookie keys do not protect against another process running as
the user. Site storage (including localStorage and IndexedDB) and extension
storage are not Rich Browser-encrypted vaults and may contain tokens saved by sites or
extensions. Profile separation does not make them separate OS security principals.
See Microsoft's [user data folder](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/user-data-folder)
and [profile API](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2profile)
documentation. Chromium's [app-bound protection](https://chromium.googlesource.com/chromium/src/+/refs/heads/main/chrome/browser/os_crypt/app_bound_encryption_win.cc)
depends on its privileged service and supported installation, not a WebView2
setting that Rich Browser can enable.

General local data
such as history, notes, conversations, downloads and connection settings is not
a secret vault: sensitive text entered there, or connection values not marked
secret, can be persisted as ordinary data. OS-account isolation and disk
encryption remain relevant; neither is a promise of resistance
to malware already running as the user.

## Reporting a vulnerability

**Do not open a public issue for security problems.**

Use GitHub's [private vulnerability reporting](https://github.com/loveashzxc/Rich-Browser/security/advisories/new).

Include:

- A description of the issue and its impact.
- Steps to reproduce (a proof of concept helps).
- Affected version / commit, and your Windows version.

We'll keep you updated and credit you in the release notes unless you'd rather stay anonymous.

Please give us a reasonable window to fix the issue before any public disclosure. We practice coordinated disclosure and won't take legal action against good-faith research.
