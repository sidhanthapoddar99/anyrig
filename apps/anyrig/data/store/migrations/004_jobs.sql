-- One row for each background job. `body` holds the whole job as JSON, and the other columns repeat what a
-- query needs, and what is left when the body cannot be read any more. An open job may still run, or its output
-- is not here yet.
CREATE TABLE jobs (
    id         TEXT    PRIMARY KEY,
    owner      TEXT    NOT NULL CHECK (owner <> ''),
    server     TEXT,
    open       INTEGER NOT NULL CHECK (open IN (0, 1)),
    created_at INTEGER NOT NULL,
    changed_at INTEGER NOT NULL,
    body       TEXT    NOT NULL CHECK (body <> '')
) STRICT, WITHOUT ROWID;

CREATE INDEX jobs_open ON jobs (id) WHERE open = 1;

-- What a server said about the saves of a job, so that a list needs no question to a bucket. `place` is `a` or
-- `b` in a bucket, `r` for the results there, or `here`. No address of an object stands here, because a signed
-- one is a key.
CREATE TABLE saves (
    job     TEXT    NOT NULL,
    place   TEXT    NOT NULL CHECK (place IN ('a', 'b', 'r', 'here')),
    number  INTEGER NOT NULL CHECK (number > 0),
    server  TEXT    NOT NULL,
    made_at INTEGER NOT NULL,
    bytes   INTEGER NOT NULL CHECK (bytes >= 0),
    -- `whole`, `changed` for a whole one whose files were written meanwhile, or why it is none.
    state   TEXT    NOT NULL CHECK (state <> ''),
    PRIMARY KEY (job, place, number)
) STRICT, WITHOUT ROWID;

-- What the saves and results of a job that is not closed can still add to a bucket. It counts there like a copy that
-- is under way, because a server sends them without this computer.
CREATE TABLE saves_coming (
    job    TEXT    NOT NULL,
    -- The record of the bucket.
    bucket TEXT    NOT NULL,
    adds   INTEGER NOT NULL CHECK (adds >= 0),
    PRIMARY KEY (bucket, job)
) STRICT, WITHOUT ROWID;

-- What the saves and results of a job cost in traffic on their way out of one of its servers, in millionths of a
-- dollar: until now, and with all that can still follow until its end. A later end adds what its saves can cost in that
-- time. The server's own record says nothing of it, because each look at the job changes it, also after the server is
-- gone.
CREATE TABLE saves_sent (
    server   TEXT    NOT NULL,
    job      TEXT    NOT NULL,
    so_far   INTEGER NOT NULL CHECK (so_far >= 0),
    most     INTEGER NOT NULL CHECK (most >= so_far),
    each     INTEGER NOT NULL CHECK (each >= 0),
    per_hour INTEGER NOT NULL CHECK (per_hour >= 0),
    PRIMARY KEY (server, job)
) STRICT, WITHOUT ROWID;
