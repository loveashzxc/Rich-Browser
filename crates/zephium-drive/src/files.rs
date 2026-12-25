//! The Drive calls a Rich account makes, all inside the app's hidden folder.

use std::collections::BTreeMap;

use reqwest::header;
use serde::{Deserialize, Deserializer};

use crate::client::{bounded, Session, MAX_ANSWER};
use crate::DriveError;

const FIELDS: &str = "id,name,size,createdTime,sha256Checksum,appProperties,description";
const PAGES: usize = 10;

/// A file of the app's folder, as Drive describes it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    /// Drive's id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Bytes.
    #[serde(deserialize_with = "number")]
    pub size: u64,
    /// RFC 3339, so it sorts as text.
    pub created_time: String,
    /// Lower-case hex of what Drive holds.
    #[serde(rename = "sha256Checksum")]
    pub sha256: String,
    /// Values only this application sees.
    pub app_properties: BTreeMap<String, String>,
    /// Free text.
    pub description: String,
}

/// Drive writes 64-bit numbers as strings.
fn number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    String::deserialize(deserializer)?
        .parse()
        .map_err(serde::de::Error::custom)
}

/// Whose Drive this is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// The address the person signed in with.
    pub email: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// An id that can stand in a path as it is.
fn plain(id: &str) -> Result<&str, DriveError> {
    let usable = !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    usable.then_some(id).ok_or(DriveError::Missing)
}

async fn json<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
) -> Result<T, DriveError> {
    let status = response.status().as_u16();
    let bytes = bounded(response, MAX_ANSWER).await?;
    serde_json::from_slice(&bytes).map_err(|_| DriveError::Refused(status))
}

impl Session {
    /// The address of the signed-in person.
    pub async fn account(&self) -> Result<Account, DriveError> {
        #[derive(Deserialize)]
        struct About {
            user: User,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct User {
            email_address: String,
        }
        let url = format!("{}/drive/v3/about", self.ends.api);
        let response = self
            .call(|http| http.get(format!("{url}?fields=user(emailAddress)")))
            .await?;
        let about: About = json(response).await?;
        Ok(Account {
            email: about.user.email_address,
        })
    }

    /// Every file of the app's folder.
    pub async fn list(&self) -> Result<Vec<Entry>, DriveError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Page {
            #[serde(default)]
            files: Vec<Entry>,
            next_page_token: Option<String>,
        }
        let mut files = Vec::new();
        let mut next: Option<String> = None;
        for _ in 0..PAGES {
            let mut url = url::Url::parse(&format!("{}/drive/v3/files", self.ends.api))
                .map_err(|_| DriveError::Missing)?;
            url.query_pairs_mut()
                .append_pair("spaces", "appDataFolder")
                .append_pair("pageSize", "1000")
                .append_pair("fields", &format!("nextPageToken,files({FIELDS})"));
            if let Some(token) = &next {
                url.query_pairs_mut().append_pair("pageToken", token);
            }
            let page: Page = json(self.call(|http| http.get(url.clone())).await?).await?;
            files.extend(page.files);
            next = page.next_page_token;
            if next.is_none() {
                return Ok(files);
            }
        }
        // More files than this app ever keeps: do not act on a part of them.
        Err(DriveError::TooLarge)
    }

    /// A new file in the app's folder. It counts only once Drive reports the
    /// size and checksum of what was sent; anything else is removed.
    pub async fn upload(
        &self,
        name: &str,
        properties: &BTreeMap<String, String>,
        description: &str,
        content: &[u8],
    ) -> Result<Entry, DriveError> {
        let metadata = serde_json::json!({
            "name": name,
            "parents": ["appDataFolder"],
            "appProperties": properties,
            "description": description,
        })
        .to_string();
        let start = format!(
            "{}/upload/drive/v3/files?uploadType=resumable&fields={FIELDS}",
            self.ends.api
        );
        let response = self
            .call(|http| {
                http.post(&start)
                    .header(header::CONTENT_TYPE, "application/json; charset=UTF-8")
                    .header("X-Upload-Content-Length", content.len())
                    .body(metadata.clone())
            })
            .await?;
        // The one address this client takes from an answer: it has to be
        // Drive's own upload address.
        let session = response
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .filter(|url| url.starts_with(&format!("{}/upload/", self.ends.api)))
            .ok_or(DriveError::Unverified)?
            .to_owned();
        let response = self
            .call_with(&self.upload, |http| {
                http.put(&session).body(content.to_vec())
            })
            .await?;
        let entry: Entry = json(response).await?;
        let sum = hex(ring::digest::digest(&ring::digest::SHA256, content).as_ref());
        if entry.size != content.len() as u64 || !entry.sha256.eq_ignore_ascii_case(&sum) {
            if !entry.id.is_empty() {
                let _ = self.delete(&entry.id).await;
            }
            return Err(DriveError::Unverified);
        }
        Ok(entry)
    }

    /// A file's bytes, refused past `limit`.
    pub async fn download(&self, id: &str, limit: usize) -> Result<Vec<u8>, DriveError> {
        let url = format!("{}/drive/v3/files/{}?alt=media", self.ends.api, plain(id)?);
        bounded(self.call(|http| http.get(&url)).await?, limit).await
    }

    /// Removes a file for good. One already gone is removed.
    pub async fn delete(&self, id: &str) -> Result<(), DriveError> {
        let url = format!("{}/drive/v3/files/{}", self.ends.api, plain(id)?);
        match self.call(|http| http.delete(&url)).await {
            Ok(_) | Err(DriveError::Missing) => Ok(()),
            Err(error) => Err(error),
        }
    }
}
