-- The database of ma-veille 0.5.0 with a few items, for the upgrade scenario of run.sh on a
-- machine that has none: what a user of that version brings to a newer one. Never update
-- its tables to a newer version's.
CREATE TABLE items (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    guid         TEXT    NOT NULL UNIQUE,
    source_name  TEXT    NOT NULL,
    title        TEXT    NOT NULL,
    url          TEXT,
    summary      TEXT,
    published_at INTEGER,
    fetched_at   INTEGER NOT NULL,
    read         INTEGER NOT NULL DEFAULT 0,
    kind         TEXT    NOT NULL
);
CREATE INDEX idx_items_read ON items(read);
CREATE INDEX idx_items_fetched_at ON items(fetched_at DESC);

INSERT INTO items (guid, source_name, title, url, summary, published_at, fetched_at, read, kind) VALUES
    ('old-1', 'Feed A', 'Read before the upgrade', 'https://example.com/A/old-1', '<p>Old</p>', 1798000000, 1798000100, 1, 'rss'),
    ('old-2', 'Feed A', 'Unread before the upgrade', NULL, NULL, NULL, 1798000100, 0, 'rss'),
    ('brew:formula:formula-1', 'Homebrew', 'New formula: formula-1', 'https://formulae.brew.sh/formula/formula-1', NULL, NULL, 1798000100, 0, 'brew');
