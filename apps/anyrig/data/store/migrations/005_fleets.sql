-- Fleets, pools and served models. `body` holds the whole thing as JSON, and the other columns repeat what a
-- query needs. Which servers belong to one is not written here: each server's own record carries the request
-- key that it was started with, and that key names its fleet, pool or model. So no crash can leave a server
-- that its fleet does not know.
CREATE TABLE fleets (
    id         TEXT    PRIMARY KEY,
    kind       TEXT    NOT NULL CHECK (kind IN ('fleet', 'pool', 'model')),
    name       TEXT    NOT NULL CHECK (name <> ''),
    open       INTEGER NOT NULL CHECK (open IN (0, 1)),
    changed_at INTEGER NOT NULL,
    body       TEXT    NOT NULL CHECK (body <> ''),
    -- The one limit in dollars over all of its servers: what the request key of each begins with, the most in
    -- millionths of a dollar, and since when it counts. Without a time it counts the last 24 hours. Whoever
    -- gives one of these servers more time reads it here. A model has none.
    keys       TEXT    CHECK (keys <> ''),
    most       INTEGER,
    since      INTEGER,
    CHECK ((keys IS NULL) = (most IS NULL))
) STRICT, WITHOUT ROWID;

-- Two open ones of a kind never share a name, because the name is what a person types to end one.
CREATE UNIQUE INDEX fleets_open ON fleets (kind, name) WHERE open = 1;

-- The work of a fleet, one row for each task. A lost one is named and never repeated by itself.
CREATE TABLE fleet_tasks (
    fleet    TEXT    NOT NULL,
    number   INTEGER NOT NULL CHECK (number > 0),
    words    TEXT    NOT NULL,
    -- The member that it belongs to, when the same command runs once on every member.
    member   INTEGER,
    state    TEXT    NOT NULL CHECK (state IN ('waiting', 'running', 'done', 'failed', 'lost', 'given-up')),
    -- The server that has it, or had it last, and the background job that it is there. The job's ID is written
    -- here before the job begins, so that no task ever has two.
    server   TEXT,
    job      TEXT,
    tries    INTEGER NOT NULL DEFAULT 0,
    failures INTEGER NOT NULL DEFAULT 0,
    code     INTEGER,
    ended_at INTEGER,
    -- Whether its output, and the files that were asked for, are on this computer.
    fetched  INTEGER NOT NULL DEFAULT 0 CHECK (fetched IN (0, 1)),
    -- Why it is lost, or what its result lacks.
    why      TEXT,
    PRIMARY KEY (fleet, number)
) STRICT, WITHOUT ROWID;

-- A server of a pool from the moment it is given out. Until then it waits.
CREATE TABLE pool_taken (
    server TEXT    PRIMARY KEY,
    pool   TEXT    NOT NULL,
    -- The key of the request that took it. Asking again with it gives the same server back.
    request TEXT,
    at     INTEGER NOT NULL,
    -- 1 for one that nobody gets, because the pool ends it. Each look asks for its end until it is gone.
    ends   INTEGER NOT NULL CHECK (ends IN (0, 1))
) STRICT, WITHOUT ROWID;

-- One row a minute for each model that says how busy it is. What it did not say is empty and never 0.
CREATE TABLE model_samples (
    model             TEXT    NOT NULL,
    at                INTEGER NOT NULL,
    running           REAL,
    waiting           REAL,
    cache             REAL,
    prompt_tokens     REAL,
    generation_tokens REAL,
    PRIMARY KEY (model, at)
) STRICT, WITHOUT ROWID;

-- The servers whose end somebody asked for. One that is gone and does not stand here was lost, and only such
-- a one is ever replaced.
CREATE TABLE ends_asked (
    server TEXT    PRIMARY KEY,
    at     INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
