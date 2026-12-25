//! A stand-in for Google on 127.0.0.1: consent, tokens and the app's folder,
//! with every trouble the client has to live through. For tests and test
//! builds; it holds nothing on disk.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::oauth::{base64url, SCOPE};

const MAX_BODY: usize = 80 * 1024 * 1024;

/// What the next requests run into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Uploads find the Drive full.
    Full,
    /// This many API requests are told to wait.
    Busy(u32),
    /// This many API requests meet a server error.
    ServerError(u32),
    /// The person withdrew the access at Google.
    Revoked,
    /// The access token in use stopped working.
    Stale,
    /// Uploads arrive damaged.
    Damaged,
    /// Consent comes back without the folder permission.
    Unticked,
    /// The person presses "Cancel" on the consent page.
    Declined,
    /// An upload is answered this many milliseconds late.
    Slow(u64),
    /// Another computer's key header lands just before the next one here.
    Rival,
    /// Removing a file is refused.
    KeepsFiles,
    /// The next sign-ins are another person's, whose folder is empty.
    Stranger,
}

#[derive(Clone)]
struct File {
    id: String,
    name: String,
    bytes: Vec<u8>,
    created: u64,
    properties: BTreeMap<String, String>,
    description: String,
}

#[derive(Default)]
struct State {
    files: Vec<File>,
    uploads: HashMap<String, File>,
    /// Code to PKCE challenge.
    codes: HashMap<String, String>,
    refresh: HashSet<String>,
    access: HashSet<String>,
    /// Tokens of the other person.
    strangers: HashSet<String>,
    troubles: Vec<Trouble>,
    seen: Vec<String>,
    counter: u64,
}

impl State {
    fn next(&mut self, kind: &str) -> String {
        self.counter += 1;
        format!("{kind}-{}", self.counter)
    }

    fn has(&self, trouble: Trouble) -> bool {
        self.troubles.contains(&trouble)
    }
}

/// The running stand-in.
pub struct Fake {
    port: u16,
    state: Arc<Mutex<State>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Fake {
    /// Listens on a port of 127.0.0.1; `0` picks a free one.
    pub async fn start(port: u16) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port)).await?;
        let port = listener.local_addr()?.port();
        let state = Arc::new(Mutex::new(State::default()));
        let served = state.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, served.clone(), port));
            }
        });
        Ok(Self { port, state })
    }

    /// Where it listens.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Adds a trouble; [`Fake::mend`] takes them all away.
    pub fn trouble(&self, trouble: Trouble) {
        let mut state = lock(&self.state);
        match trouble {
            Trouble::Revoked => {
                state.refresh.clear();
                state.access.clear();
            }
            Trouble::Stale => state.access.clear(),
            other => state.troubles.push(other),
        }
    }

    /// Back to working.
    pub fn mend(&self) {
        lock(&self.state).troubles.clear();
    }

    /// The files of the folder, oldest first: name and bytes.
    pub fn files(&self) -> Vec<(String, Vec<u8>)> {
        lock(&self.state)
            .files
            .iter()
            .map(|file| (file.name.clone(), file.bytes.clone()))
            .collect()
    }

    /// Every request line so far.
    pub fn requests(&self) -> Vec<String> {
        lock(&self.state).seen.clone()
    }
}

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    bearer: Option<String>,
    body: Vec<u8>,
}

struct Answer {
    status: u16,
    location: Option<String>,
    body: Vec<u8>,
}

fn answer(status: u16, body: Value) -> Answer {
    Answer {
        status,
        location: None,
        body: body.to_string().into_bytes(),
    }
}

fn refused(status: u16, reason: &str) -> Answer {
    answer(
        status,
        json!({"error": {"code": status, "errors": [{"reason": reason}]}}),
    )
}

async fn read(stream: &mut TcpStream, port: u16) -> Option<Request> {
    let mut data = Vec::new();
    let mut chunk = vec![0; 64 * 1024];
    let head = loop {
        if let Some(at) = data.windows(4).position(|end| end == b"\r\n\r\n") {
            break at;
        }
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 || data.len() > 64 * 1024 {
            return None;
        }
        data.extend_from_slice(&chunk[..read]);
    };
    let text = String::from_utf8(data[..head].to_vec()).ok()?;
    let mut lines = text.split("\r\n");
    let mut words = lines.next()?.split(' ');
    let (method, target) = (words.next()?.to_owned(), words.next()?);
    let url = url::Url::parse(&format!("http://127.0.0.1:{port}{target}")).ok()?;
    let mut length = 0;
    let mut bearer = None;
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().ok()?;
        } else if name.eq_ignore_ascii_case("authorization") {
            bearer = value.trim().strip_prefix("Bearer ").map(str::to_owned);
        }
    }
    if length > MAX_BODY {
        return None;
    }
    let mut body = data.split_off(head + 4);
    while body.len() < length {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(length);
    Some(Request {
        method,
        path: url.path().to_owned(),
        query: url.query_pairs().into_owned().collect(),
        bearer,
        body,
    })
}

async fn serve(mut stream: TcpStream, state: Arc<Mutex<State>>, port: u16) {
    let Some(request) = read(&mut stream, port).await else {
        return;
    };
    let (answer, late) = {
        let mut state = lock(&state);
        state
            .seen
            .push(format!("{} {}", request.method, request.path));
        let late = state.troubles.iter().find_map(|trouble| match trouble {
            Trouble::Slow(late) if request.method == "PUT" => Some(*late),
            _ => None,
        });
        (route(&mut state, &request, port), late)
    };
    if let Some(late) = late {
        tokio::time::sleep(std::time::Duration::from_millis(late)).await;
    }
    let location = answer
        .location
        .map(|to| format!("Location: {to}\r\n"))
        .unwrap_or_default();
    let head = format!(
        "HTTP/1.1 {} X\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n",
        answer.status,
        answer.body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(&answer.body).await;
    let _ = stream.shutdown().await;
}

fn consent(state: &mut State, request: &Request) -> Answer {
    let asked = |key: &str| request.query.get(key).cloned().unwrap_or_default();
    if asked("scope") != SCOPE || asked("code_challenge_method") != "S256" {
        return refused(400, "invalid_request");
    }
    let mut back = match url::Url::parse(&asked("redirect_uri")) {
        Ok(url) if url.host_str() == Some("127.0.0.1") => url,
        _ => return refused(400, "redirect_uri_mismatch"),
    };
    if state.has(Trouble::Declined) {
        back.query_pairs_mut().append_pair("error", "access_denied");
    } else {
        let code = state.next("code");
        state.codes.insert(code.clone(), asked("code_challenge"));
        back.query_pairs_mut().append_pair("code", &code);
    }
    back.query_pairs_mut().append_pair("state", &asked("state"));
    Answer {
        status: 302,
        location: Some(back.into()),
        body: Vec::new(),
    }
}

fn token(state: &mut State, request: &Request) -> Answer {
    let form: HashMap<String, String> = url::form_urlencoded::parse(&request.body)
        .into_owned()
        .collect();
    let field = |key: &str| form.get(key).cloned().unwrap_or_default();
    let invalid = || answer(400, json!({"error": "invalid_grant"}));
    let mut body = json!({"expires_in": 3599, "token_type": "Bearer"});
    match field("grant_type").as_str() {
        "authorization_code" => {
            let challenge = base64url(
                ring::digest::digest(&ring::digest::SHA256, field("code_verifier").as_bytes())
                    .as_ref(),
            );
            if state.codes.remove(&field("code")) != Some(challenge) {
                return invalid();
            }
            let refresh = state.next("refresh");
            if state.has(Trouble::Stranger) {
                state.strangers.insert(refresh.clone());
            }
            state.refresh.insert(refresh.clone());
            body["refresh_token"] = json!(refresh);
            body["scope"] = json!(if state.has(Trouble::Unticked) {
                "openid"
            } else {
                SCOPE
            });
        }
        "refresh_token" => {
            if !state.refresh.contains(&field("refresh_token")) {
                return invalid();
            }
        }
        _ => return invalid(),
    }
    let access = state.next("access");
    let refresh = body["refresh_token"]
        .as_str()
        .map_or_else(|| field("refresh_token"), str::to_owned);
    if state.strangers.contains(&refresh) {
        state.strangers.insert(access.clone());
    }
    state.access.insert(access.clone());
    body["access_token"] = json!(access);
    answer(200, body)
}

fn described(file: &File) -> Value {
    let sum: String = ring::digest::digest(&ring::digest::SHA256, &file.bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    json!({
        "id": file.id,
        "name": file.name,
        "size": file.bytes.len().to_string(),
        "createdTime": format!("2026-01-01T00:00:00.{:06}Z", file.created),
        "sha256Checksum": sum,
        "appProperties": file.properties,
        "description": file.description,
    })
}

fn route(state: &mut State, request: &Request, port: u16) -> Answer {
    let path = request.path.as_str();
    match (request.method.as_str(), path) {
        ("GET", "/o/oauth2/v2/auth") => return consent(state, request),
        ("POST", "/token") => return token(state, request),
        ("POST", "/revoke") => {
            state.refresh.clear();
            state.access.clear();
            return answer(200, json!({}));
        }
        _ => {}
    }
    if !request
        .bearer
        .as_ref()
        .is_some_and(|token| state.access.contains(token))
    {
        return refused(401, "authError");
    }
    for trouble in &mut state.troubles {
        match trouble {
            Trouble::Busy(left) if *left > 0 => {
                *left -= 1;
                return refused(429, "rateLimitExceeded");
            }
            Trouble::ServerError(left) if *left > 0 => {
                *left -= 1;
                return refused(503, "backendError");
            }
            _ => {}
        }
    }
    let stranger = request
        .bearer
        .as_ref()
        .is_some_and(|token| state.strangers.contains(token));
    match (request.method.as_str(), path) {
        ("GET", "/drive/v3/about") if stranger => {
            answer(200, json!({"user": {"emailAddress": "other@example.com"}}))
        }
        ("GET", "/drive/v3/files") if stranger => answer(200, json!({"files": []})),
        ("GET", "/drive/v3/about") => {
            answer(200, json!({"user": {"emailAddress": "person@example.com"}}))
        }
        ("GET", "/drive/v3/files") => {
            let files: Vec<Value> = state.files.iter().map(described).collect();
            answer(200, json!({"files": files}))
        }
        ("POST", "/upload/drive/v3/files") => {
            if state.has(Trouble::Full) {
                return refused(403, "storageQuotaExceeded");
            }
            let Ok(metadata) = serde_json::from_slice::<Value>(&request.body) else {
                return refused(400, "badRequest");
            };
            if metadata["parents"] != json!(["appDataFolder"]) {
                return refused(403, "insufficientPermissions");
            }
            let id = state.next("file");
            let file = File {
                id: id.clone(),
                name: metadata["name"].as_str().unwrap_or_default().to_owned(),
                bytes: Vec::new(),
                created: state.counter,
                properties: serde_json::from_value(metadata["appProperties"].clone())
                    .unwrap_or_default(),
                description: metadata["description"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            };
            state.uploads.insert(id.clone(), file);
            Answer {
                status: 200,
                location: Some(format!("http://127.0.0.1:{port}/upload/session/{id}")),
                body: Vec::new(),
            }
        }
        ("PUT", _) if path.starts_with("/upload/session/") => {
            let id = path.trim_start_matches("/upload/session/");
            let Some(mut file) = state.uploads.remove(id) else {
                return refused(404, "notFound");
            };
            file.bytes = request.body.clone();
            if state.has(Trouble::Damaged) {
                if let Some(byte) = file.bytes.first_mut() {
                    *byte ^= 1;
                }
            }
            if file.name == "rich-vault-1" && state.has(Trouble::Rival) {
                let mut rival = file.clone();
                rival.id = state.next("file");
                rival.bytes = b"another computer's header".to_vec();
                state.files.push(rival);
                state.troubles.retain(|t| *t != Trouble::Rival);
            }
            let described = described(&file);
            state.files.push(file);
            answer(200, described)
        }
        ("GET" | "DELETE", _) if path.starts_with("/drive/v3/files/") => {
            let id = path.trim_start_matches("/drive/v3/files/");
            let Some(at) = state.files.iter().position(|file| file.id == id) else {
                return refused(404, "notFound");
            };
            if request.method == "GET" {
                Answer {
                    status: 200,
                    location: None,
                    body: state.files[at].bytes.clone(),
                }
            } else if state.has(Trouble::KeepsFiles) {
                refused(403, "forbidden")
            } else {
                state.files.remove(at);
                answer(204, json!({}))
            }
        }
        _ => refused(404, "notFound"),
    }
}
