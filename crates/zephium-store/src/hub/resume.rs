//! The profile's reading places, one value in its own database, so clearing or
//! deleting the profile takes them with it.

use rusqlite::{params, Connection, OptionalExtension};
use zephium_core::ids::{ItemId, ProfileId};
use zephium_core::resume::{ResumeBook, ResumePoint, ScrollMetrics};

use super::Hub;

const KEY: &str = "resume";

pub(super) fn edit(
    conn: &Connection,
    change: impl FnOnce(&mut ResumeBook) -> bool,
) -> rusqlite::Result<()> {
    let mut book = read(conn)?;
    if change(&mut book) {
        conn.execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = ?2",
            params![KEY, book.to_stored()],
        )?;
    }
    Ok(())
}

fn read(conn: &Connection) -> rusqlite::Result<ResumeBook> {
    Ok(conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [KEY], |row| {
            row.get::<_, String>(0)
        })
        .optional()?
        .map(|stored| ResumeBook::parse(&stored))
        .unwrap_or_default())
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

impl Hub {
    pub(crate) fn resume_note(
        &mut self,
        profile: ProfileId,
        page: &str,
        tab: ItemId,
        scroll: ScrollMetrics,
    ) {
        if !self.registry.contains(&profile) {
            return;
        }
        // The address is never written to a log.
        if let Err(error) = self
            .profile_conn(profile)
            .and_then(|conn| edit(conn, |book| book.note(page, tab, scroll, now())))
        {
            eprintln!("store: reading place not saved for profile {profile}: {error}");
        }
    }

    pub(crate) fn resume_offer(
        &mut self,
        profile: ProfileId,
        page: &str,
        tab: ItemId,
    ) -> Option<ResumePoint> {
        if !self.registry.contains(&profile) {
            return None;
        }
        let book = read(self.profile_conn(profile).ok()?).ok()?;
        book.offer(page, tab, now())
    }
}
