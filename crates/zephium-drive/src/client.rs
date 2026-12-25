//! The signed-in connection: where it goes, how it keeps itself signed in,
//! and what an answer means. Redirects are never followed, every body is
//! bounded, and the addresses are fixed.

use std::sync::{Mutex as Plain, PoisonError, RwLock};
use std::time::{Duration, Instant};

use reqwest::{header, RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

use crate::DriveError;

/// The application as Google knows it. Desktop apps cannot keep a secret, and
/// Google's "secret" for them is sent as such.
#[derive(Clone, Debug)]
pub struct App {
    /// The OAuth client id.
    pub client_id: String,
    /// The OAuth client secret of a desktop client, when it has one.
    pub client_secret: Option<String>,
}

impl App {
    /// What this build was given; `None` leaves the account unavailable.
    pub fn from_build() -> Option<Self> {
        let client_id = option_env!("RICH_GOOGLE_CLIENT_ID")?;
        (!client_id.is_empty()).then(|| Self {
            client_id: client_id.to_owned(),
            client_secret: option_env!("RICH_GOOGLE_CLIENT_SECRET").map(str::to_owned),
        })
    }
}

/// The proxy the person set in the browser, or none for the system's.
static PROXY: RwLock<Option<String>> = RwLock::new(None);

/// Sends everything from now on through `proxy`, an `http://` or `socks5h://`
/// address, as the person's pages are.
pub fn set_proxy(proxy: Option<String>) {
    *PROXY.write().unwrap_or_else(PoisonError::into_inner) = proxy;
}

fn proxy() -> Option<String> {
    PROXY.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The addresses used. A release build has one set.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub(crate) consent: String,
    pub(crate) token: String,
    pub(crate) revoke: String,
    pub(crate) api: String,
    pub(crate) secure: bool,
    /// The longest an answer may stay silent, uploads apart.
    pub(crate) quiet: Duration,
}

/// An upload is silent until all of it has arrived, so only this bounds it.
const UPLOAD: Duration = Duration::from_secs(60 * 60);
const QUIET: Duration = Duration::from_secs(60);

impl Endpoints {
    /// Google.
    pub fn google() -> Self {
        Self {
            consent: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
            api: "https://www.googleapis.com".into(),
            secure: true,
            quiet: QUIET,
        }
    }

    /// The stand-in on this computer, for test builds only.
    #[cfg(any(test, feature = "fake-server"))]
    pub fn loopback(port: u16) -> Self {
        let base = format!("http://127.0.0.1:{port}");
        Self {
            consent: format!("{base}/o/oauth2/v2/auth"),
            token: format!("{base}/token"),
            revoke: format!("{base}/revoke"),
            api: base,
            secure: false,
            quiet: QUIET,
        }
    }

    #[cfg(test)]
    pub(crate) fn impatient(mut self, quiet: Duration) -> Self {
        self.quiet = quiet;
        self
    }

    fn builder(&self, proxy: Option<&str>) -> Result<reqwest::ClientBuilder, DriveError> {
        let builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(self.secure)
            .connect_timeout(Duration::from_secs(15));
        let Some(proxy) = proxy else {
            return Ok(builder);
        };
        // A proxy that cannot be used stops the request: it never goes around.
        let through = reqwest::Proxy::all(proxy).map_err(|_| DriveError::Offline)?;
        Ok(builder.proxy(through.no_proxy(reqwest::NoProxy::from_string("127.0.0.1,localhost"))))
    }

    pub(crate) fn http(&self) -> Result<reqwest::Client, DriveError> {
        self.quiet_client(proxy().as_deref())
    }

    fn quiet_client(&self, proxy: Option<&str>) -> Result<reqwest::Client, DriveError> {
        self.builder(proxy)?
            .read_timeout(self.quiet)
            .timeout(Duration::from_secs(15 * 60))
            .build()
            .map_err(|_| DriveError::Offline)
    }

    /// For sending a body: `read_timeout` counts from the start of a request
    /// until its answer, so it would cut off a large one on a slow line.
    fn sending(&self, proxy: Option<&str>) -> Result<reqwest::Client, DriveError> {
        self.builder(proxy)?
            .timeout(UPLOAD)
            .build()
            .map_err(|_| DriveError::Offline)
    }
}

/// The two clients of a session, for the proxy they were built for.
#[derive(Clone)]
struct Clients {
    proxy: Option<String>,
    http: reqwest::Client,
    upload: reqwest::Client,
}

impl Clients {
    fn build(ends: &Endpoints, proxy: Option<String>) -> Result<Self, DriveError> {
        Ok(Self {
            http: ends.quiet_client(proxy.as_deref())?,
            upload: ends.sending(proxy.as_deref())?,
            proxy,
        })
    }
}

/// The most an answer that is not a backup may be.
pub(crate) const MAX_ANSWER: usize = 1024 * 1024;
const ATTEMPTS: u32 = 4;

pub(crate) async fn bounded(mut response: Response, limit: usize) -> Result<Vec<u8>, DriveError> {
    let announced = response.content_length().unwrap_or(0);
    if announced > limit as u64 {
        return Err(DriveError::TooLarge);
    }
    let mut body = Vec::with_capacity(announced as usize);
    while let Some(chunk) = response.chunk().await.map_err(|_| DriveError::Offline)? {
        if body.len() + chunk.len() > limit {
            return Err(DriveError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// What a refusal of the Drive API means.
async fn refusal(response: Response) -> DriveError {
    #[derive(Deserialize)]
    struct Body {
        error: Inner,
    }
    #[derive(Deserialize)]
    struct Inner {
        #[serde(default)]
        errors: Vec<Reason>,
    }
    #[derive(Deserialize)]
    struct Reason {
        reason: String,
    }
    let status = response.status();
    let reasons: Vec<String> = match bounded(response, MAX_ANSWER).await {
        Ok(bytes) => serde_json::from_slice::<Body>(&bytes)
            .map(|body| body.error.errors.into_iter().map(|e| e.reason).collect())
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    let has = |wanted: &str| reasons.iter().any(|reason| reason == wanted);
    match status.as_u16() {
        401 => DriveError::SignedOut,
        403 if has("storageQuotaExceeded") => DriveError::Full,
        403 if has("rateLimitExceeded") || has("userRateLimitExceeded") => DriveError::Busy,
        403 if has("insufficientPermissions") => DriveError::NoAccess,
        404 => DriveError::Missing,
        429 | 500..=599 => DriveError::Busy,
        other => DriveError::Refused(other),
    }
}

/// A token, wiped when dropped. It has no way to be printed.
#[derive(Deserialize)]
#[serde(from = "String")]
pub(crate) struct Secret(pub Zeroizing<String>);

impl From<String> for Secret {
    fn from(text: String) -> Self {
        Self(Zeroizing::new(text))
    }
}

/// A token answer.
#[derive(Deserialize)]
pub(crate) struct Tokens {
    pub access_token: Secret,
    #[serde(default)]
    pub expires_in: u64,
    pub refresh_token: Option<Secret>,
    pub scope: Option<String>,
}

pub(crate) async fn token_request(
    http: &reqwest::Client,
    ends: &Endpoints,
    app: &App,
    grant: &[(&str, &str)],
) -> Result<Tokens, DriveError> {
    // In a block: the builder cannot cross the await below.
    let body = {
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        form.append_pair("client_id", &app.client_id);
        if let Some(secret) = &app.client_secret {
            form.append_pair("client_secret", secret);
        }
        form.extend_pairs(grant);
        Zeroizing::new(form.finish())
    };
    let response = http
        .post(&ends.token)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(body.as_bytes().to_vec())
        .send()
        .await
        .map_err(|_| DriveError::Offline)?;
    let status = response.status();
    let bytes = Zeroizing::new(bounded(response, MAX_ANSWER).await?);
    if status.is_success() {
        return serde_json::from_slice(&bytes).map_err(|_| DriveError::Refused(status.as_u16()));
    }
    #[derive(Deserialize)]
    struct Error {
        error: String,
    }
    Err(match serde_json::from_slice::<Error>(&bytes) {
        Ok(body) if body.error == "invalid_grant" => DriveError::SignedOut,
        _ if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS => {
            DriveError::Busy
        }
        _ => DriveError::Refused(status.as_u16()),
    })
}

/// A signed-in connection to the person's Drive.
pub struct Session {
    clients: Plain<Clients>,
    pub(crate) ends: Endpoints,
    app: App,
    refresh: Zeroizing<String>,
    access: Mutex<Option<(Zeroizing<String>, Instant)>>,
    pause: Duration,
}

impl Session {
    /// From a kept sign-in. Nothing is sent until something is asked for.
    pub fn resume(
        ends: Endpoints,
        app: App,
        refresh: Zeroizing<String>,
    ) -> Result<Self, DriveError> {
        Ok(Self {
            clients: Plain::new(Clients::build(&ends, proxy())?),
            ends,
            app,
            refresh,
            access: Mutex::new(None),
            pause: Duration::from_secs(1),
        })
    }

    /// The clients for the proxy in force now.
    fn clients(&self) -> Result<Clients, DriveError> {
        let proxy = proxy();
        let mut kept = self.clients.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.proxy != proxy {
            *kept = Clients::build(&self.ends, proxy)?;
        }
        Ok(kept.clone())
    }

    /// The sign-in to keep, sealed, for the next start.
    pub fn refresh_token(&self) -> &str {
        &self.refresh
    }

    pub(crate) async fn grant(&self, token: Zeroizing<String>, seconds: u64) {
        // Given up a minute early, so a token never expires on the way.
        let life = Duration::from_secs(seconds.saturating_sub(60));
        *self.access.lock().await = Some((token, Instant::now() + life));
    }

    /// Waits between attempts are this long at first, and double.
    #[cfg(test)]
    pub(crate) fn hurried(mut self) -> Self {
        self.pause = Duration::from_millis(1);
        self
    }

    /// Ends the sign-in at Google. The copies stay.
    pub async fn sign_out(&self) -> Result<(), DriveError> {
        let body = Zeroizing::new(
            url::form_urlencoded::Serializer::new(String::new())
                .append_pair("token", &self.refresh)
                .finish(),
        );
        let response = self
            .clients()?
            .http
            .post(&self.ends.revoke)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body.as_bytes().to_vec())
            .send()
            .await
            .map_err(|_| DriveError::Offline)?;
        // A token Google no longer knows is as revoked as can be.
        match response.status().as_u16() {
            200 | 400 => Ok(()),
            _ => Err(refusal(response).await),
        }
    }

    async fn access(&self) -> Result<Zeroizing<String>, DriveError> {
        let mut kept = self.access.lock().await;
        if let Some((token, until)) = kept.as_ref() {
            if Instant::now() < *until {
                return Ok(token.clone());
            }
        }
        let tokens = token_request(
            &self.clients()?.http,
            &self.ends,
            &self.app,
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", &self.refresh),
            ],
        )
        .await?;
        let life = Duration::from_secs(tokens.expires_in.saturating_sub(60));
        let token = tokens.access_token.0;
        *kept = Some((token.clone(), Instant::now() + life));
        Ok(token)
    }

    /// One API call: signed, repeated while Google asks to wait, and signed
    /// again once if the token went stale.
    pub(crate) async fn call(
        &self,
        request: impl Fn(&reqwest::Client) -> RequestBuilder,
    ) -> Result<Response, DriveError> {
        let client = self.clients()?.http;
        self.call_with(&client, request).await
    }

    /// The same for a call that sends a body.
    pub(crate) async fn call_sending(
        &self,
        request: impl Fn(&reqwest::Client) -> RequestBuilder,
    ) -> Result<Response, DriveError> {
        let client = self.clients()?.upload;
        self.call_with(&client, request).await
    }

    async fn call_with(
        &self,
        client: &reqwest::Client,
        request: impl Fn(&reqwest::Client) -> RequestBuilder,
    ) -> Result<Response, DriveError> {
        let mut renewed = false;
        let mut attempt = 0;
        loop {
            let token = match self.access().await {
                Err(DriveError::Busy) if attempt + 1 < ATTEMPTS => {
                    self.wait(&mut attempt).await;
                    continue;
                }
                other => other?,
            };
            let response = request(client)
                .bearer_auth(token.as_str())
                .send()
                .await
                .map_err(|_| DriveError::Offline)?;
            if response.status().is_success() {
                return Ok(response);
            }
            if response.status() == StatusCode::UNAUTHORIZED && !renewed {
                renewed = true;
                *self.access.lock().await = None;
                continue;
            }
            match refusal(response).await {
                DriveError::Busy if attempt + 1 < ATTEMPTS => self.wait(&mut attempt).await,
                other => return Err(other),
            }
        }
    }

    async fn wait(&self, attempt: &mut u32) {
        tokio::time::sleep(self.pause * 2u32.pow(*attempt)).await;
        *attempt += 1;
    }
}
