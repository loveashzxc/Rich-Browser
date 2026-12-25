//! Sign-in for a desktop application: the person approves in a browser page
//! and Google sends the browser back to a listener that exists only on this
//! computer, only for this attempt. PKCE and a random state tie the answer to
//! the question.

use std::time::Duration;

use base64::Engine;
use ring::rand::SecureRandom;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use zeroize::Zeroizing;

use crate::client::{token_request, App, Endpoints, Session};
use crate::DriveError;

/// How long a sign-in may take.
pub const SIGN_IN_TIME: Duration = Duration::from_secs(300);
/// The one permission asked for: the app's own hidden folder.
pub(crate) const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";
const MAX_REQUEST: usize = 8 * 1024;
/// A connection that says nothing is dropped, so it cannot hold up the answer.
const IDLE: Duration = Duration::from_secs(2);

pub(crate) fn base64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn random() -> Result<Zeroizing<String>, DriveError> {
    let mut bytes = Zeroizing::new([0; 32]);
    ring::rand::SystemRandom::new()
        .fill(bytes.as_mut())
        .map_err(|_| DriveError::Local)?;
    Ok(Zeroizing::new(base64url(bytes.as_ref())))
}

/// A sign-in that waits for the person.
pub struct SignIn {
    listener: TcpListener,
    ends: Endpoints,
    app: App,
    verifier: Zeroizing<String>,
    state: String,
    redirect: String,
    url: String,
}

impl SignIn {
    /// Opens the listener and writes the address to show the person.
    pub async fn start(ends: Endpoints, app: App) -> Result<Self, DriveError> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|_| DriveError::Local)?;
        let port = listener.local_addr().map_err(|_| DriveError::Local)?.port();
        let verifier = random()?;
        let state = random()?.to_string();
        let challenge =
            base64url(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref());
        let redirect = format!("http://127.0.0.1:{port}");
        let url = url::Url::parse_with_params(
            &ends.consent,
            [
                ("client_id", app.client_id.as_str()),
                ("redirect_uri", &redirect),
                ("response_type", "code"),
                ("scope", SCOPE),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                ("state", &state),
            ],
        )
        .map_err(|_| DriveError::Local)?
        .into();
        Ok(Self {
            listener,
            ends,
            app,
            verifier,
            state,
            redirect,
            url,
        })
    }

    /// How the address of Google's answer begins.
    pub fn answer_address(&self) -> String {
        format!("{}/?", self.redirect)
    }

    /// The page to open.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Waits for Google's answer and trades it for a sign-in. `page` is the
    /// HTML the browser shows once the answer is in.
    pub async fn finish(self, page: &str) -> Result<Session, DriveError> {
        let code = tokio::time::timeout(SIGN_IN_TIME, self.answer(page))
            .await
            .map_err(|_| DriveError::Cancelled)??;
        drop(self.listener);
        let http = self.ends.http()?;
        let tokens = token_request(
            &http,
            &self.ends,
            &self.app,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("code_verifier", &self.verifier),
                ("redirect_uri", &self.redirect),
            ],
        )
        .await?;
        // Google lets a person sign in and leave the permission unticked.
        if !tokens
            .scope
            .as_deref()
            .is_some_and(|given| given.split(' ').any(|scope| scope == SCOPE))
        {
            return Err(DriveError::NoAccess);
        }
        let refresh = tokens.refresh_token.ok_or(DriveError::NoAccess)?.0;
        let session = Session::resume(self.ends, self.app, refresh)?;
        session
            .grant(tokens.access_token.0, tokens.expires_in)
            .await;
        Ok(session)
    }

    /// The code from the first request that carries this attempt's state.
    /// Anything else is turned away and the wait goes on.
    async fn answer(&self, page: &str) -> Result<Zeroizing<String>, DriveError> {
        loop {
            let Ok((mut stream, _)) = self.listener.accept().await else {
                return Err(DriveError::Local);
            };
            let Ok(Some(path)) = tokio::time::timeout(IDLE, request_path(&mut stream)).await else {
                continue;
            };
            let query: std::collections::HashMap<_, _> =
                url::Url::parse(&format!("{}{path}", self.redirect))
                    .map(|url| url.query_pairs().into_owned().collect())
                    .unwrap_or_default();
            let ours = query.get("state") == Some(&self.state);
            if !ours || !(query.contains_key("code") || query.contains_key("error")) {
                respond(&mut stream, "404 Not Found", "").await;
                continue;
            }
            respond(&mut stream, "200 OK", page).await;
            return match query.get("code") {
                Some(code) => Ok(Zeroizing::new(code.clone())),
                // Only the person saying no is a cancelled sign-in.
                None if query
                    .get("error")
                    .is_some_and(|said| said == "access_denied") =>
                {
                    Err(DriveError::Cancelled)
                }
                None => Err(DriveError::Refused(400)),
            };
        }
    }
}

/// The path of a `GET`, once its headers are in.
async fn request_path(stream: &mut TcpStream) -> Option<String> {
    let mut request = Vec::new();
    let mut chunk = [0; 1024];
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 || request.len() + read > MAX_REQUEST {
            return None;
        }
        request.extend_from_slice(&chunk[..read]);
    }
    let line = request.split(|&byte| byte == b'\r').next()?;
    let mut words = std::str::from_utf8(line).ok()?.split(' ');
    if words.next()? != "GET" {
        return None;
    }
    words
        .next()
        .filter(|path| path.starts_with('/'))
        .map(str::to_owned)
}

async fn respond(stream: &mut TcpStream, status: &str, page: &str) {
    let answer = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         Connection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = stream.write_all(answer.as_bytes()).await;
    let _ = stream.shutdown().await;
}
