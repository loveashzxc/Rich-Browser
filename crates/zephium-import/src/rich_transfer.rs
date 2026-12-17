//! Explicit transfer only. Never open a live Zephium database or accept a path over IPC.
use super::{
    ImportError, ImportNode, ImportedVisit, Locations, Os, Profile, MAX_NODES, MAX_TREE_DEPTH,
};
use serde_json::Value;
use std::io::Read;

const ID: &str = "transfer-v1";
const MAX_BYTES: u64 = 32 * 1024 * 1024;

fn path(locations: &Locations) -> Option<std::path::PathBuf> {
    if locations.os != Os::Windows {
        return None;
    }
    Some(
        locations
            .local_app_data
            .as_ref()?
            .join("RichBrowserImport")
            .join("transfer-v1.json"),
    )
}

pub(super) fn profiles(locations: &Locations) -> Vec<Profile> {
    if !path(locations).is_some_and(|p| p.is_file()) {
        return Vec::new();
    }
    vec![Profile {
        id: ID.into(),
        name: "Zephium".into(),
        bookmarks: true,
        history: true,
        essentials: false,
        open_tabs: false,
    }]
}

fn read(locations: &Locations, profile: &str) -> Result<Value, ImportError> {
    if profile != ID {
        return Err(ImportError::Missing);
    }
    let file = path(locations).ok_or(ImportError::Missing)?;
    for item in [file.as_path(), file.parent().ok_or(ImportError::Missing)?] {
        let meta = item.symlink_metadata()?;
        if meta.is_symlink() {
            return Err(ImportError::Permission);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(ImportError::Permission);
            }
        }
    }
    let mut bytes = Vec::new();
    std::fs::File::open(file)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(ImportError::Unreadable);
    }
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| ImportError::Unreadable)?;
    if data["format"] != ID {
        return Err(ImportError::Unreadable);
    }
    Ok(data)
}

fn link(value: &Value) -> Result<String, ImportError> {
    let raw = value.as_str().ok_or(ImportError::Unreadable)?;
    if raw.len() > 8192 || !zephium_core::navigation::is_allowed_str(raw) {
        return Err(ImportError::Unreadable);
    }
    let url = url::Url::parse(raw).map_err(|_| ImportError::Unreadable)?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(ImportError::Unreadable);
    }
    Ok(raw.into())
}

fn title(value: &Value) -> Result<String, ImportError> {
    value
        .as_str()
        .filter(|s| s.len() <= 4096)
        .map(str::to_owned)
        .ok_or(ImportError::Unreadable)
}

fn tree(value: &Value, depth: usize, left: &mut usize) -> Result<Vec<ImportNode>, ImportError> {
    if depth > MAX_TREE_DEPTH {
        return Err(ImportError::Unreadable);
    }
    value
        .as_array()
        .ok_or(ImportError::Unreadable)?
        .iter()
        .map(|row| {
            *left = left.checked_sub(1).ok_or(ImportError::Unreadable)?;
            let title = title(&row["title"])?;
            if let Some(children) = row.get("children") {
                Ok(ImportNode::Folder {
                    title,
                    children: tree(children, depth + 1, left)?,
                })
            } else {
                Ok(ImportNode::Link {
                    title,
                    url: link(&row["url"])?,
                })
            }
        })
        .collect()
}

pub(super) fn bookmarks(
    locations: &Locations,
    profile: &str,
) -> Result<Vec<ImportNode>, ImportError> {
    let mut left = MAX_NODES;
    tree(&read(locations, profile)?["bookmarks"], 0, &mut left)
}

pub(super) fn history(
    locations: &Locations,
    profile: &str,
    since: i64,
    now: i64,
    limit: usize,
) -> Result<Vec<ImportedVisit>, ImportError> {
    let data = read(locations, profile)?;
    let rows = data["history"].as_array().ok_or(ImportError::Unreadable)?;
    if rows.len() > limit {
        return Err(ImportError::Unreadable);
    }
    let mut visits = Vec::new();
    for row in rows {
        let visited_at = row["visited_at"].as_i64().ok_or(ImportError::Unreadable)?;
        if (since..=now).contains(&visited_at) {
            visits.push(ImportedVisit {
                url: link(&row["url"])?,
                title: title(&row["title"])?,
                visited_at,
            });
        }
    }
    visits.sort_by_key(|row| std::cmp::Reverse(row.visited_at));
    Ok(visits)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_staged_copy_is_eligible() {
        let home = tempfile::tempdir().unwrap();
        let loc = Locations::scratch(Os::Windows, home.path());
        assert!(profiles(&loc).is_empty());
        let file = path(&loc).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let data = serde_json::json!({"format":ID, "bookmarks":[{"title":"A","children":[{"title":"B","url":"https://example.org/"}]}],"history":[{"title":"B","url":"https://example.org/","visited_at":2}]});
        std::fs::write(&file, data.to_string()).unwrap();
        assert_eq!(bookmarks(&loc, ID).unwrap().len(), 1);
        assert!(bookmarks(&loc, "../").is_err());
        assert_eq!(history(&loc, ID, 1, 3, 5).unwrap().len(), 1);
        assert!(history(&loc, ID, 3, 4, 5).unwrap().is_empty());
        assert!(link(&Value::from("file:///C:/test")).is_err());
        assert!(link(&Value::from("https://a:b@example.org/")).is_err());
        std::fs::write(file, "{}").unwrap();
        assert!(bookmarks(&loc, ID).is_err());
    }
}
