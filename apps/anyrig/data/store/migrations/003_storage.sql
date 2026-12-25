-- How large each kept thing was, and when. A bucket grows, so what it cost is the sum over the times between two
-- sizes. The thing itself is a row of `records` with the kind `kept`.
CREATE TABLE kept_sizes (
    id    TEXT    NOT NULL,
    at    INTEGER NOT NULL,
    bytes INTEGER NOT NULL CHECK (bytes >= 0),
    PRIMARY KEY (id, at)
) STRICT, WITHOUT ROWID;

-- What this computer knows of a file that it put into a bucket. A provider's list says how large a file is and not
-- what is in it, so without a row here a file that is there already counts as another one.
CREATE TABLE kept_files (
    bucket     TEXT    NOT NULL,
    key        TEXT    NOT NULL,
    bytes      INTEGER NOT NULL CHECK (bytes >= 0),
    changed_at INTEGER NOT NULL,
    sha256     TEXT    NOT NULL,
    -- The server whose word the hash is. Nothing when this computer sent the file, or when the provider checked it.
    by_server  TEXT,
    PRIMARY KEY (bucket, key)
) STRICT, WITHOUT ROWID;

-- Every copy to or from a bucket. It holds no address that opens a file.
CREATE TABLE kept_copies (
    id         TEXT    PRIMARY KEY,
    bucket     TEXT    NOT NULL,
    server     TEXT,
    source     TEXT    NOT NULL,
    target     TEXT    NOT NULL,
    files      INTEGER,
    bytes      INTEGER,
    -- What it can add to the bucket. It counts there until the copy has ended.
    adds       INTEGER NOT NULL DEFAULT 0 CHECK (adds >= 0),
    -- What its traffic costs at most, in millionths of a dollar: what left the bucket, and what left the server. The
    -- account of the bucket pays the first, and that of the server the second.
    bucket_sent INTEGER NOT NULL DEFAULT 0 CHECK (bucket_sent >= 0),
    server_sent INTEGER NOT NULL DEFAULT 0 CHECK (server_sent >= 0),
    -- `whole`, `broken-off`, or nothing while nobody has seen how it ended.
    outcome    TEXT,
    started_at INTEGER NOT NULL,
    ended_at   INTEGER
) STRICT, WITHOUT ROWID;

CREATE INDEX kept_copies_of ON kept_copies (bucket, started_at);
CREATE INDEX kept_copies_by ON kept_copies (server) WHERE server_sent > 0;
CREATE INDEX kept_copies_open ON kept_copies (bucket) WHERE ended_at IS NULL;

-- The pieces of a large file that a provider holds until they are one file. They bill, and no list of the bucket
-- shows them, so without a row here nobody could drop those of a program that was killed.
CREATE TABLE kept_pieces (
    copy   TEXT NOT NULL,
    bucket TEXT NOT NULL,
    key    TEXT NOT NULL,
    -- The provider's own name for them.
    id     TEXT NOT NULL,
    PRIMARY KEY (bucket, key, id)
) STRICT, WITHOUT ROWID;
