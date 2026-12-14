"""Export only web bookmarks and recent visits from a clean offline profile copy."""

import argparse
import json
import re
import sqlite3
import stat
import time
from pathlib import Path
from urllib.parse import urlsplit


def web_url(raw):
    if not isinstance(raw, str) or not raw.lower().startswith(("http://", "https://")):
        return False
    try:
        parts = urlsplit(raw)
        _ = parts.port
    except ValueError:
        return False
    return (
        parts.scheme in ("https", "http")
        and bool(parts.hostname)
        and parts.username is None
        and parts.password is None
        and len(raw.encode()) <= 8192
        and not any(ord(c) < 32 for c in raw)
        and "\\" not in raw
    )


def ordinary(path):
    meta = path.lstat()
    return not (path.is_symlink() or getattr(meta, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)


def offline(source):
    if not ordinary(source) or not source.is_file():
        raise ValueError("Select a regular offline profile copy")
    if any(Path(str(source) + suffix).exists() for suffix in ("-wal", "-shm", "-journal")):
        raise ValueError("Use a consistent standalone SQLite backup without sidecars")
    return sqlite3.connect(source.resolve().as_uri() + "?mode=ro&immutable=1", uri=True)


def tab_links(source, snapshot):
    # A cold, same-directory pair only. Never open or replay these addresses.
    match = re.fullmatch(r"profile-([0-7][0-9A-HJKMNP-TV-Z]{25})\.sqlite", source.name)
    if not match or snapshot != source.with_name("meta.sqlite"):
        raise ValueError("Use the matching profile-ID.sqlite and meta.sqlite offline copies")
    owner = match.group(1)
    db = offline(snapshot)
    try:
        db.execute("PRAGMA trusted_schema=OFF")
        db.execute("PRAGMA query_only=ON")
        row = db.execute(
            "SELECT data FROM session_snapshot WHERE id=1 AND schema_version=2 "
            "AND length(CAST(data AS BLOB)) BETWEEN 1 AND 16777216"
        ).fetchone()
        if not row:
            raise ValueError("No compatible offline session")
        session = json.loads(row[0])
    finally:
        db.close()
    profiles = [p for p in session["profiles"] if p["id"] == owner]
    if len(profiles) != 1 or profiles[0]["kind"] not in ("Default", "Named"):
        raise ValueError("Profile mismatch")
    spaces = {s["id"]: s["profile"] for s in session["spaces"]}
    if len(spaces) != len(session["spaces"]):
        raise ValueError("Ambiguous space ownership")
    links = {}
    for item in session["items"]:
        placement = item["placement"]
        if len(placement) != 1 or not set(placement) <= {"Favorites", "Space"}:
            raise ValueError("Unknown placement")
        space = next(iter(placement.values()))["space"]
        if spaces[space] != owner:
            continue
        tab = item["kind"].get("Tab")
        if tab and web_url(tab["url"]) and len(tab["title"].encode()) <= 4096:
            links.setdefault(tab["url"], {"url": tab["url"], "title": tab["title"] or tab["url"][:512]})
    return list(links.values())


def extract(source, now, snapshot=None):
    db = offline(source)
    try:
        db.execute("PRAGMA trusted_schema=OFF")
        db.execute("PRAGMA query_only=ON")
        if db.execute("PRAGMA user_version").fetchone()[0] not in range(33, 43):
            raise ValueError("Unverified schema")
        if db.execute("PRAGMA integrity_check").fetchall() != [("ok",)]:
            raise ValueError("Integrity check failed")
        result = {"format": "transfer-v1", "bookmarks": [], "history": []}
        rows = db.execute(
            "SELECT id,parent_id,title,url FROM bookmarks ORDER BY position,id LIMIT 50001"
        ).fetchall()
        if len(rows) > 50000:
            raise ValueError("Bookmark limit exceeded")
        folders = {None: result["bookmarks"]}
        parents = {}
        for ident, parent, _, url in rows:
            if url is None:
                folders[ident] = []
                parents[ident] = parent
        skipped = 0
        for ident, parent, title, url in rows:
            cursor = parent
            depth = 0
            while cursor is not None:
                depth += 1
                if depth >= 48 or cursor not in parents:
                    raise ValueError("Invalid or excessively deep folder tree")
                cursor = parents[cursor]
            if url is None:
                folders[parent].append({"title": title, "children": folders[ident]})
            elif web_url(url):
                folders[parent].append({"title": title, "url": url})
            else:
                skipped += 1
        for url, title, visited in db.execute(
            "SELECT url,title,visited_at FROM history WHERE visited_at BETWEEN ? AND ? "
            "ORDER BY visited_at DESC LIMIT 50000", (now - 180 * 86400, now)
        ):
            if web_url(url) and len(title.encode()) <= 4096:
                result["history"].append({"url": url, "title": title, "visited_at": visited})
            else:
                skipped += 1
        if snapshot is not None:
            links = tab_links(source, snapshot)
            if links:
                if len(rows) + len(links) + 1 > 50000:
                    raise ValueError("Bookmark limit exceeded")
                result["bookmarks"].append({"title": "Zephium Tabs", "children": links})
        return result, skipped
    finally:
        db.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("offline_copy", type=Path)
    parser.add_argument("private_directory", type=Path)
    parser.add_argument("--tabs-from", type=Path, help="Copy tab URLs as bookmarks from offline meta.sqlite")
    args = parser.parse_args()
    if not ordinary(args.private_directory) or not args.private_directory.is_dir():
        raise ValueError("Select an ordinary private destination directory")
    data, skipped = extract(args.offline_copy, int(time.time()), args.tabs_from)
    raw = json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode()
    if len(raw) > 32 * 1024 * 1024:
        raise ValueError("Transfer exceeds 32 MiB")
    with (args.private_directory / "transfer-v1.json").open("xb") as target:
        target.write(raw)
    print("Recent visits:", len(data["history"]), "Skipped records:", skipped)


if __name__ == "__main__":
    main()
