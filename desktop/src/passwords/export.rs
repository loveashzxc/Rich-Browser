//! Saved passwords to a file the person chose. Neither the passwords nor the
//! path reach chrome or a log.
use super::PasswordRefusal;
use std::future::Future;
use std::io::Write;
use std::path::{Component, Path, PathBuf, Prefix};
use zephium_credentials::passwords::Zeroizing;

pub(super) type Read = Result<(Zeroizing<Vec<u8>>, u32), PasswordRefusal>;

/// A drive of this computer, as for a file to import.
pub(super) fn on_disk(path: &Path) -> bool {
    matches!(path.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::Disk(_)))
}

/// The steps in their only order: a place, the person's approval, the
/// passwords, the file. Nothing is written before the last one. `None` when
/// the person chose no place, otherwise how many passwords the file has.
pub(super) async fn run<Permit, Reading: Future<Output = Read>>(
    choose: impl Future<Output = Option<PathBuf>>,
    approve: impl Future<Output = Result<Permit, PasswordRefusal>>,
    read: impl FnOnce(Permit) -> Reading,
    still: impl Fn() -> bool,
) -> Result<Option<u32>, PasswordRefusal> {
    let Some(path) = choose.await else {
        return Ok(None);
    };
    if !on_disk(&path) {
        return Err(PasswordRefusal::NotWritten);
    }
    let check = || still().then_some(()).ok_or(PasswordRefusal::Changed);
    check()?;
    let permit = approve.await?;
    check()?;
    let (csv, count) = read(permit).await?;
    check()?;
    let write = move || crate::data_export::write_export(&path, |file| file.write_all(&csv));
    match tokio::task::spawn_blocking(write).await {
        Ok(Ok(())) => Ok(Some(count)),
        _ => Err(PasswordRefusal::NotWritten),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn secrets() -> Read {
        Ok((Zeroizing::new(b"invented".to_vec()), 1))
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn the_file_appears_only_after_every_step_and_replaces_a_whole_one() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("пароли.csv");
        std::fs::write(&path, "an older and much longer file").unwrap();
        let written = run(
            async { Some(path.clone()) },
            async { Ok(7) },
            |permit| async move {
                assert_eq!(permit, 7);
                secrets()
            },
            || true,
        );
        assert_eq!(written.await, Ok(Some(1)));
        assert_eq!(std::fs::read(&path).unwrap(), b"invented");
        assert_eq!(names(folder.path()), ["пароли.csv"]);
    }

    #[tokio::test]
    async fn a_step_that_stops_creates_nothing_and_reads_nothing_further() {
        let folder = tempfile::tempdir().unwrap();
        let kept = folder.path().join("kept.csv");
        std::fs::write(&kept, "before").unwrap();
        // No place chosen: Windows Hello never opens.
        let none = run(
            async { None },
            async { panic!("asked without a place") },
            |(): ()| async { secrets() },
            || true,
        );
        assert_eq!(none.await, Ok(None));
        // Windows Hello refused or cancelled: no password is read.
        for reason in [PasswordRefusal::Cancelled, PasswordRefusal::Denied] {
            let refused = run(
                async { Some(kept.clone()) },
                async { Err(reason) },
                |(): ()| async { panic!("read without an approval") },
                || true,
            );
            assert_eq!(refused.await, Err(reason));
        }
        // Another profile or a closed page, at each moment it can happen.
        for lasts in 0..3 {
            let asked = Cell::new(0);
            let left = run(
                async { Some(kept.clone()) },
                async { Ok(()) },
                |()| async { secrets() },
                || asked.replace(asked.get() + 1) < lasts,
            );
            assert_eq!(left.await, Err(PasswordRefusal::Changed));
            assert_eq!(asked.get(), lasts + 1);
        }
        assert_eq!(std::fs::read(&kept).unwrap(), b"before");
        assert_eq!(names(folder.path()), ["kept.csv"]);
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_written_leaves_no_piece_of_itself() {
        let folder = tempfile::tempdir().unwrap();
        // A folder has the name; then a folder that is not there; then a share.
        let taken = folder.path().join("taken.csv");
        std::fs::create_dir(&taken).unwrap();
        for path in [
            taken,
            folder.path().join("absent").join("passwords.csv"),
            PathBuf::from(r"\\synthetic.invalid\share\passwords.csv"),
        ] {
            let failed = run(
                async { Some(path) },
                async { Ok(()) },
                |()| async { secrets() },
                || true,
            );
            assert_eq!(failed.await, Err(PasswordRefusal::NotWritten));
        }
        assert_eq!(names(folder.path()), ["taken.csv"]);
    }
}
