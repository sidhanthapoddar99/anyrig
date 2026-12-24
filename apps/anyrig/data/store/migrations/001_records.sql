-- One row for each record. `body` holds the whole record as JSON. The other columns repeat what a query
-- needs, and what ending a server needs when its body cannot be read any more.
CREATE TABLE records (
    id          TEXT    PRIMARY KEY,
    kind        TEXT    NOT NULL,
    owner       TEXT    NOT NULL CHECK (owner <> ''),
    requester   TEXT    NOT NULL CHECK (requester <> ''),
    open        INTEGER NOT NULL CHECK (open IN (0, 1)),
    provider    TEXT    NOT NULL,
    profile     TEXT    NOT NULL,
    account_id  TEXT    NOT NULL,
    provider_id TEXT,
    created_at  INTEGER NOT NULL,
    changed_at  INTEGER NOT NULL,
    body        TEXT    NOT NULL CHECK (body <> '')
) STRICT, WITHOUT ROWID;

CREATE INDEX records_open ON records (kind, id) WHERE open = 1;
