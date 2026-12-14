"""Export only web bookmarks and recent visits from a clean offline profile copy."""

import argparse
import json
import sqlite3
import time
from pathlib import Path
from urllib.parse import urlsplit


def web_url(raw):
    parts = urlsplit(raw)
    return (
        parts.scheme in ("https", "http")
        and bool(parts.hostname)
        and parts.username is None
        and parts.password is None
        and len(raw.encode()) <= 8192
        and not any(ord(c) < 32 for c in raw)
        and "\\" not in raw
    )


def extract(source, now):
    if source.is_symlink() or not source.is_file():
        raise ValueError("Select a regular offline profile copy")
    if any(Path(str(source) + suffix).exists() for suffix in ("-wal", "-shm", "-journal")):
        raise ValueError("Use a consistent standalone SQLite backup without sidecars")
    db = sqlite3.connect(source.resolve().as_uri() + "?mode=ro&immutable=1", uri=True)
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
        return result, skipped
    finally:
        db.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("offline_copy", type=Path)
    parser.add_argument("private_directory", type=Path)
    args = parser.parse_args()
    data, skipped = extract(args.offline_copy, int(time.time()))
    raw = json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode()
    if len(raw) > 32 * 1024 * 1024:
        raise ValueError("Transfer exceeds 32 MiB")
    with (args.private_directory / "transfer-v1.json").open("xb") as target:
        target.write(raw)
    print("Recent visits:", len(data["history"]), "Skipped records:", skipped)


if __name__ == "__main__":
    main()
