-- What a server did while a command ran on it, one row for each sample. They are far too many for the body of a
-- record. Nothing about money or about an end depends on them. What the server does not count is NULL, never 0.
CREATE TABLE samples (
    run          TEXT    NOT NULL,
    second       INTEGER NOT NULL CHECK (second > 0),
    seen         INTEGER NOT NULL CHECK (seen > 0),
    cpu          INTEGER NOT NULL,
    memory       INTEGER NOT NULL,
    disk_read    INTEGER,
    disk_written INTEGER,
    received     INTEGER,
    sent         INTEGER,
    gpu          INTEGER,
    gpu_memory   INTEGER,
    PRIMARY KEY (run, second)
) STRICT, WITHOUT ROWID;
