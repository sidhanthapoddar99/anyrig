-- That a person let the files of this folder go to the machines of strangers at this provider. Without a row they
-- are asked before the first copy.
CREATE TABLE agreements (
    folder    TEXT    NOT NULL CHECK (folder <> ''),
    provider  TEXT    NOT NULL CHECK (provider <> ''),
    agreed_at INTEGER NOT NULL,
    PRIMARY KEY (folder, provider)
) STRICT, WITHOUT ROWID;
