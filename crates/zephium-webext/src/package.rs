//! Immutable extension package publication shared by both native adapters.

use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::path::Path;

pub fn bytes_digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

const PUBLICATION_DIGEST_HEX: usize = 16;

/// Bind provenance, transformation revision and prepared bytes in a short
/// name: WebView2 loads extensions within MAX_PATH, and every character here
/// is one an extension's own files can't use. Publication refuses a
/// different tree at an existing name, so a collision can't swap code.
pub fn publication_identity(source: &str, revision: &str, prepared: &str) -> String {
    let digest = bytes_digest(format!("{source}\0{revision}\0{prepared}").as_bytes());
    format!("pkg-{}", &digest[..PUBLICATION_DIGEST_HEX])
}

/// Packages published before names were shortened carry the full digest.
pub fn is_long_publication(name: &str) -> bool {
    name.len() > "pkg-".len() + PUBLICATION_DIGEST_HEX
}

/// Hash a bounded regular-file tree, including unambiguous relative names.
/// Publication only accepts trees produced by the safe archive boundary.
pub fn tree_digest(root: &Path) -> io::Result<String> {
    digest_except(root, None)
}

fn digest_except(root: &Path, except: Option<&Path>) -> io::Result<String> {
    fn visit(
        root: &Path,
        except: Option<&Path>,
        directory: &Path,
        hash: &mut Sha256,
        entries: &mut usize,
        bytes: &mut u64,
    ) -> io::Result<()> {
        let limits = crate::archive::Limits::default();
        let mut children = Vec::new();
        for entry in std::fs::read_dir(directory)? {
            if children.len() + *entries >= limits.entries {
                return Err(io::Error::other("too many package files"));
            }
            children.push(entry?);
        }
        children.sort_by_key(|entry| entry.file_name());
        for entry in children {
            *entries += 1;
            if *entries > limits.entries {
                return Err(io::Error::other("too many package files"));
            }
            let path = entry.path();
            let relative = path.strip_prefix(root).map_err(io::Error::other)?;
            let name = relative
                .to_str()
                .ok_or_else(|| io::Error::other("invalid package filename"))?;
            let kind = entry.file_type()?;
            // A link or a junction is not a directory here, so it is never
            // skipped: it fails below as a nonregular entry.
            if kind.is_dir()
                && except.is_some_and(|except| {
                    relative == except
                        || (except.parent() == Some(relative) && holds_only(&path, except))
                })
            {
                continue;
            }
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name.as_bytes());
            if kind.is_dir() {
                hash.update([0]);
                visit(root, except, &path, hash, entries, bytes)?;
            } else if kind.is_file() {
                hash.update([1]);
                let mut file = std::fs::File::open(&path)?;
                let length = file.metadata()?.len();
                *bytes = bytes
                    .checked_add(length)
                    .ok_or_else(|| io::Error::other("package too large"))?;
                if length > limits.file || *bytes > limits.total {
                    return Err(io::Error::other("package too large"));
                }
                hash.update(length.to_le_bytes());
                let copied =
                    io::copy(&mut file.by_ref().take(length + 1), &mut DigestWriter(hash))?;
                if copied != length {
                    return Err(io::Error::other("package changed during hashing"));
                }
            } else {
                return Err(io::Error::other("package contains a nonregular entry"));
            }
        }
        Ok(())
    }
    let mut hash = Sha256::new();
    visit(root, except, root, &mut hash, &mut 0, &mut 0)?;
    Ok(format!("{:x}", hash.finalize()))
}

/// Whether `directory` holds the real directory `only` names and nothing else.
fn holds_only(directory: &Path, only: &Path) -> bool {
    let Ok(mut entries) = std::fs::read_dir(directory) else {
        return false;
    };
    let first = entries.next();
    entries.next().is_none()
        && first.is_some_and(|entry| {
            entry.is_ok_and(|entry| {
                Some(entry.file_name().as_os_str()) == only.file_name()
                    && entry.file_type().is_ok_and(|kind| kind.is_dir())
            })
        })
}

/// Whether the published tree is the prepared one. The engine writes its rule
/// indexes into a loaded package and rebuilds them on every add, so that one
/// directory is left out unless the package itself carries it. Nothing in the
/// published tree is touched: another profile may be running it.
fn is_published(staged: &Path, target: &Path, digest: &str) -> io::Result<bool> {
    let cache = Path::new("_metadata").join("generated_indexed_rulesets");
    let except = (!staged.join(&cache).exists()).then_some(cache.as_path());
    Ok(target.is_dir() && digest_except(target, except)? == digest)
}

struct DigestWriter<'a>(&'a mut Sha256);
impl std::io::Write for DigestWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Never remove or overwrite an existing executable tree. A concurrent or
/// repeated publication may reuse it only when its exact prepared bytes agree.
pub fn publish_directory(staged: &Path, target: &Path) -> io::Result<()> {
    let digest = tree_digest(staged)?;
    if target.exists() {
        if is_published(staged, target, &digest)? {
            return std::fs::remove_dir_all(staged);
        }
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "different published package",
        ));
    }
    match std::fs::rename(staged, target) {
        Ok(()) => Ok(()),
        Err(_) if is_published(staged, target, &digest)? => {
            std::fs::remove_dir_all(staged)?;
            Ok(())
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A published package and a way to stage the same bytes again.
    fn published(
        files: &'static [(&'static str, &'static str)],
    ) -> (
        tempfile::TempDir,
        std::path::PathBuf,
        impl Fn(&str) -> std::path::PathBuf,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let target = root.join("target");
        let staged = move |name: &str| {
            let path = root.join(name);
            for (file, body) in files {
                let file = path.join(file);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, body).unwrap();
            }
            path
        };
        publish_directory(&staged("first"), &target).unwrap();
        (dir, target, staged)
    }

    fn index(target: &Path) -> std::path::PathBuf {
        target.join("_metadata").join("generated_indexed_rulesets")
    }

    #[test]
    fn republication_leaves_out_only_the_engines_rule_index() {
        let (_dir, target, staged) = published(&[("script.js", "trusted")]);
        std::fs::create_dir_all(index(&target)).unwrap();
        std::fs::write(index(&target).join("_ruleset1"), b"index").unwrap();
        publish_directory(&staged("again"), &target).unwrap();
        assert_eq!(
            std::fs::read(index(&target).join("_ruleset1")).unwrap(),
            b"index",
            "a profile may be running it"
        );

        std::fs::write(target.join("_metadata/other"), b"x").unwrap();
        assert!(publish_directory(&staged("beside"), &target).is_err());
        std::fs::remove_file(target.join("_metadata/other")).unwrap();
        std::fs::write(target.join("script.js"), b"replaced").unwrap();
        assert!(publish_directory(&staged("changed"), &target).is_err());
    }

    #[test]
    fn a_file_named_as_the_rule_index_is_not_left_out() {
        let (_dir, target, staged) = published(&[("script.js", "trusted")]);
        std::fs::create_dir_all(target.join("_metadata")).unwrap();
        std::fs::write(index(&target), b"x").unwrap();
        assert!(publish_directory(&staged("again"), &target).is_err());
    }

    #[test]
    fn a_rule_index_the_package_carries_is_compared() {
        let (_dir, target, staged) = published(&[
            ("script.js", "trusted"),
            ("_metadata/generated_indexed_rulesets/_ruleset1", "shipped"),
        ]);
        publish_directory(&staged("same"), &target).unwrap();
        std::fs::write(index(&target).join("_ruleset1"), b"replaced").unwrap();
        assert!(publish_directory(&staged("again"), &target).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_as_the_rule_index_is_refused_and_not_followed() {
        let (dir, target, staged) = published(&[("script.js", "trusted")]);
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep"), b"keep").unwrap();
        for link in [index(&target), target.join("_metadata")] {
            let _ = std::fs::remove_dir_all(target.join("_metadata"));
            std::fs::create_dir_all(link.parent().unwrap()).unwrap();
            assert!(std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .args([&link, &outside])
                .output()
                .unwrap()
                .status
                .success());
            assert!(publish_directory(&staged("again"), &target).is_err());
            std::fs::remove_dir(&link).unwrap();
        }
        assert_eq!(std::fs::read(outside.join("keep")).unwrap(), b"keep");
    }

    #[test]
    fn publication_names_are_short_and_bind_every_input() {
        let name = publication_identity("crx-a", "windows-1", "digest");
        assert_eq!(name.len(), "pkg-".len() + 16);
        assert!(!is_long_publication(&name));
        assert_ne!(name, publication_identity("crx-a", "windows-2", "digest"));
        assert_ne!(name, publication_identity("crx-b", "windows-1", "digest"));
        assert!(is_long_publication(&format!("pkg-{}", "a".repeat(64))));
    }

    #[test]
    fn publication_never_replaces_another_sources_executable_tree() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        let target = dir.path().join("target");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        std::fs::write(a.join("script.js"), b"trusted").unwrap();
        std::fs::write(b.join("script.js"), b"replaced").unwrap();
        publish_directory(&a, &target).unwrap();
        assert!(publish_directory(&b, &target).is_err());
        assert_eq!(std::fs::read(target.join("script.js")).unwrap(), b"trusted");
        assert!(b.is_dir());
    }
}

#[cfg(test)]
mod concurrent_tests {
    use super::*;

    #[test]
    fn simultaneous_publications_reuse_only_identical_prepared_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("published");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let handles: Vec<_> = ["signed", "unsigned"]
            .into_iter()
            .map(|code| {
                let staged = directory.path().join(code);
                std::fs::create_dir(&staged).unwrap();
                std::fs::write(staged.join("worker.js"), code).unwrap();
                let target = target.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    publish_directory(&staged, &target)
                })
            })
            .collect();
        assert_eq!(
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap().is_ok())
                .filter(|accepted| *accepted)
                .count(),
            1
        );
        assert!(["signed", "unsigned"].contains(
            &std::fs::read_to_string(target.join("worker.js"))
                .unwrap()
                .as_str()
        ));
    }
}
