-- What the providers said of their types, regions and prices, each with its age. Only the name of the login
-- stands here, and no account ID. Times are in milliseconds, and money is in millionths of a dollar. A column
-- that is NULL says that the provider did not say it.

-- One question for one login and region. `region` is the word that was asked with, which may be `any`.
CREATE TABLE catalog_lists (
    provider TEXT    NOT NULL CHECK (provider <> ''),
    profile  TEXT    NOT NULL,
    region   TEXT    NOT NULL,
    asked_at INTEGER NOT NULL,
    -- When the provider said the oldest part of the list. NULL before the first answer.
    as_of    INTEGER,
    -- Why the last question got no answer, as JSON. The list before it stays.
    problem  TEXT,
    PRIMARY KEY (provider, profile, region)
) STRICT, WITHOUT ROWID;

CREATE TABLE catalog_offers (
    provider           TEXT    NOT NULL,
    profile            TEXT    NOT NULL,
    list               TEXT    NOT NULL,
    region             TEXT    NOT NULL,
    server_type        TEXT    NOT NULL,
    capacity           TEXT    NOT NULL CHECK (capacity IN ('on-demand', 'spot')),
    price_micros       INTEGER NOT NULL CHECK (price_micros >= 0),
    now_micros         INTEGER,
    cpus               INTEGER,
    memory_mib         INTEGER,
    -- 0 is no GPU, and NULL is not known.
    gpu_count          INTEGER,
    gpu_model          TEXT,
    gpu_memory_mib     INTEGER,
    arch               TEXT,
    traffic_out_micros INTEGER,
    least_micros       INTEGER,
    after_end_micros   INTEGER,
    until              INTEGER,
    host               TEXT,
    -- The price of an hour in what the account really pays with, such as compute units, as JSON and with the worth
    -- that the provider names. NULL where that is dollars.
    own_price          TEXT,
    -- How many servers can come of it, where it is one certain machine.
    most_servers       INTEGER,
    as_of              INTEGER NOT NULL,
    PRIMARY KEY (provider, profile, list, region, server_type, capacity)
) STRICT, WITHOUT ROWID;

CREATE INDEX catalog_offers_gpu ON catalog_offers (gpu_model, price_micros);

CREATE TABLE catalog_regions (
    provider TEXT    NOT NULL,
    profile  TEXT    NOT NULL,
    name     TEXT    NOT NULL,
    place    TEXT,
    country  TEXT,
    -- Thousandths of a degree north and east.
    north    INTEGER,
    east     INTEGER,
    is_on    INTEGER CHECK (is_on IN (0, 1)),
    as_of    INTEGER NOT NULL,
    PRIMARY KEY (provider, profile, name)
) STRICT, WITHOUT ROWID;

-- A price at one moment. `what` is the server type, or the model and count of the GPUs of a market, where a
-- single offer lives for days and has no yesterday.
CREATE TABLE price_points (
    provider       TEXT    NOT NULL,
    region         TEXT    NOT NULL,
    what           TEXT    NOT NULL,
    capacity       TEXT    NOT NULL CHECK (capacity IN ('on-demand', 'spot')),
    -- 'provider' for a point that the provider told, and 'seen' for one that anyrig saw itself.
    source         TEXT    NOT NULL CHECK (source IN ('provider', 'seen')),
    at             INTEGER NOT NULL,
    lowest_micros  INTEGER NOT NULL CHECK (lowest_micros >= 0),
    highest_micros INTEGER NOT NULL CHECK (highest_micros >= lowest_micros),
    -- How many offers of a market stood behind it.
    offers         INTEGER,
    PRIMARY KEY (provider, region, what, capacity, source, at)
) STRICT, WITHOUT ROWID;

-- When a provider was last asked for the past of one type, also when it said nothing new.
CREATE TABLE price_questions (
    provider TEXT    NOT NULL,
    region   TEXT    NOT NULL,
    what     TEXT    NOT NULL,
    asked_at INTEGER NOT NULL,
    PRIMARY KEY (provider, region, what)
) STRICT, WITHOUT ROWID;

-- Why anyrig chose the place of a server, because the prices and credits of that day are gone later.
CREATE TABLE catalog_choices (
    server TEXT    PRIMARY KEY CHECK (server <> ''),
    reason TEXT    NOT NULL,
    at     INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
