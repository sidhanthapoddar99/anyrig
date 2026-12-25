-- How busy each server is. Nothing about money or about an end depends on any of it.

-- One look at a server, with its counters as they were read. What nobody could tell is NULL, never 0.
CREATE TABLE looks (
    server           TEXT    NOT NULL,
    at               INTEGER NOT NULL,
    up               INTEGER,
    cpu_busy         INTEGER,
    cpu_all          INTEGER,
    cores            INTEGER,
    memory_used      INTEGER,
    memory_total     INTEGER,
    disk_used        INTEGER,
    disk_total       INTEGER,
    received         INTEGER,
    sent             INTEGER,
    gpus             INTEGER,
    gpu_busy         INTEGER,
    gpu_memory_used  INTEGER,
    gpu_memory_total INTEGER,
    PRIMARY KEY (server, at)
) STRICT, WITHOUT ROWID;

-- The servers that gave no answer to the last look. A row goes with the first answer.
CREATE TABLE silences (
    server TEXT    PRIMARY KEY,
    since  INTEGER NOT NULL,
    last   INTEGER NOT NULL,
    times  INTEGER NOT NULL CHECK (times > 0),
    why    TEXT    NOT NULL
) STRICT, WITHOUT ROWID;

-- What is left of the looks once they are deleted.
CREATE TABLE use_hours (
    server       TEXT    NOT NULL,
    hour         INTEGER NOT NULL,
    seconds_seen INTEGER NOT NULL CHECK (seconds_seen BETWEEN 1 AND 3600),
    idle_seconds INTEGER NOT NULL CHECK (idle_seconds BETWEEN 0 AND seconds_seen),
    cpu_mean     INTEGER,
    cpu_most     INTEGER,
    memory_mean  INTEGER,
    memory_most  INTEGER,
    gpu_seconds  INTEGER NOT NULL,
    gpu_mean     INTEGER,
    gpu_most     INTEGER,
    net_mean     INTEGER,
    net_most     INTEGER,
    PRIMARY KEY (server, hour)
) STRICT, WITHOUT ROWID;

-- What each run used, summed up once at its end. The body is JSON, because it is kept for ever and only read
-- whole. The other columns repeat what a query needs.
CREATE TABLE run_use (
    run      TEXT    PRIMARY KEY,
    server   TEXT    NOT NULL,
    ended_at INTEGER NOT NULL,
    body     TEXT    NOT NULL CHECK (body <> '')
) STRICT, WITHOUT ROWID;

-- When old looks were last put together into hours. One row.
CREATE TABLE looks_thinned (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    at  INTEGER NOT NULL
) STRICT;
