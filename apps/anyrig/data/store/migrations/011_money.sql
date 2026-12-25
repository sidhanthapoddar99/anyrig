-- What providers said about money, and what a person entered. Nothing here is ever counted against a cap:
-- the caps count anyrig's own records, because a bill is up to two days late.

-- One answer to the question about a month's bill. Every answer stays, because a bill still changes after its
-- month, and a person wants to see when.
CREATE TABLE bill_reads (
    id            INTEGER PRIMARY KEY,
    provider      TEXT    NOT NULL CHECK (provider <> ''),
    profile       TEXT    NOT NULL,
    account_id    TEXT    NOT NULL CHECK (account_id <> ''),
    month         TEXT    NOT NULL CHECK (month GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]'),
    -- The time zone in which the provider cuts that month.
    zone          TEXT    NOT NULL CHECK (zone <> ''),
    read_at       INTEGER NOT NULL,
    -- Until when the provider counted. NULL is not known.
    counted_until INTEGER,
    is_final      INTEGER NOT NULL CHECK (is_final IN (0, 1)),
    -- 'seen', 'cannot-tell' or 'not-switched-on', and what a person has to do. Beside 'seen' that is for the tag of
    -- what is kept, because only the one of the servers is on.
    tags          TEXT    NOT NULL CHECK (tags IN ('seen', 'cannot-tell', 'not-switched-on')),
    tags_fix      TEXT
) STRICT;

CREATE INDEX bill_reads_newest ON bill_reads (provider, profile, account_id, month, id);

-- One question about a bill, written down before it goes out. A provider charges for it also when its answer is
-- lost, so what asking cost is added up from here.
CREATE TABLE bill_questions (
    id         INTEGER PRIMARY KEY,
    provider   TEXT    NOT NULL CHECK (provider <> ''),
    profile    TEXT    NOT NULL,
    account_id TEXT    NOT NULL CHECK (account_id <> ''),
    month      TEXT    NOT NULL CHECK (month GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]'),
    asked_at   INTEGER NOT NULL,
    -- In millionths of a dollar.
    cost       INTEGER NOT NULL CHECK (cost >= 0)
) STRICT;

CREATE TABLE bill_lines (
    read_id INTEGER NOT NULL REFERENCES bill_reads (id),
    day     TEXT    NOT NULL,
    kind    TEXT    NOT NULL,
    part    TEXT    NOT NULL,
    tag     TEXT,
    thing   TEXT,
    what    TEXT    NOT NULL,
    -- In millionths of a dollar. What a credit or a refund takes away, and never a negative number.
    micros  INTEGER NOT NULL CHECK (micros >= 0)
) STRICT;

CREATE INDEX bill_lines_of ON bill_lines (read_id);

-- One balance or credit, as it stood at one moment. A dollar amount is in millionths and any other unit in
-- thousandths, each in a column of its own, so that no sum ever takes one for the other.
CREATE TABLE balance_reads (
    id                INTEGER PRIMARY KEY,
    -- The same for every balance of one answer. The newest answer is whole or it is not there.
    answer            INTEGER NOT NULL,
    provider          TEXT    NOT NULL CHECK (provider <> ''),
    profile           TEXT    NOT NULL,
    account_id        TEXT    NOT NULL CHECK (account_id <> ''),
    read_at           INTEGER NOT NULL,
    balance_id        TEXT    NOT NULL,
    name              TEXT    NOT NULL,
    unit              TEXT    NOT NULL CHECK (unit <> ''),
    left_micros       INTEGER,
    left_thousandths  INTEGER,
    first_micros      INTEGER,
    first_thousandths INTEGER,
    hour_micros       INTEGER,
    hour_thousandths  INTEGER,
    worth_micros      INTEGER,
    worth_from        TEXT,
    worth_as_of       TEXT,
    expires_at        INTEGER,
    only_for          TEXT    NOT NULL,
    CHECK ((unit = 'usd') = (left_micros IS NOT NULL)),
    CHECK ((unit = 'usd') = (left_thousandths IS NULL)),
    CHECK ((worth_micros IS NULL) = (worth_from IS NULL))
) STRICT;

CREATE INDEX balance_reads_of ON balance_reads (provider, profile, account_id, balance_id, id);

-- An answer without any balance is an answer too. Without this row it would look as if nobody had asked.
CREATE TABLE balance_answers (
    id         INTEGER PRIMARY KEY,
    provider   TEXT    NOT NULL CHECK (provider <> ''),
    profile    TEXT    NOT NULL,
    account_id TEXT    NOT NULL CHECK (account_id <> ''),
    read_at    INTEGER NOT NULL
) STRICT;

-- A credit that a person typed in, for a provider that tells none. A removed one stays, because a past month
-- still refers to it.
CREATE TABLE credits_entered (
    id          TEXT    PRIMARY KEY,
    account     TEXT    NOT NULL CHECK (account <> ''),
    name        TEXT    NOT NULL CHECK (name <> ''),
    unit        TEXT    NOT NULL CHECK (unit <> ''),
    micros      INTEGER,
    thousandths INTEGER,
    -- Its last day, as the person wrote it. NULL is not known, and never means that it lasts for ever.
    expires_on  TEXT,
    entered_at  INTEGER NOT NULL,
    removed_at  INTEGER,
    CHECK ((unit = 'usd') = (micros IS NOT NULL)),
    CHECK ((unit = 'usd') = (thousandths IS NULL))
) STRICT, WITHOUT ROWID;
