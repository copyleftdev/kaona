-- Kaona v1 writer connection settings. Also enable foreign_keys on readers.
PRAGMA journal_mode = WAL;
PRAGMA synchronous = FULL;
PRAGMA foreign_keys = ON;
BEGIN IMMEDIATE;
CREATE TABLE content (
    id BLOB PRIMARY KEY CHECK(length(id) = 32),
    domain TEXT NOT NULL,
    size INTEGER NOT NULL CHECK(size >= 0)
) STRICT, WITHOUT ROWID;
CREATE TABLE ledger (
    investigation BLOB NOT NULL REFERENCES content(id),
    seq INTEGER NOT NULL CHECK(seq >= 0),
    previous BLOB REFERENCES ledger(event),
    event BLOB NOT NULL UNIQUE REFERENCES content(id),
    subject BLOB NOT NULL REFERENCES content(id),
    PRIMARY KEY(investigation, seq)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER validate_append BEFORE INSERT ON ledger BEGIN
    SELECT CASE WHEN NEW.seq != COALESCE(
        (SELECT MAX(seq) + 1 FROM ledger WHERE investigation = NEW.investigation), 0)
        OR NEW.previous IS NOT
        (SELECT event FROM ledger WHERE investigation = NEW.investigation ORDER BY seq DESC LIMIT 1)
        THEN RAISE(ABORT, 'invalid ledger predecessor') END;
END;
CREATE TRIGGER ledger_update BEFORE UPDATE ON ledger BEGIN
    SELECT RAISE(ABORT, 'immutable ledger');
END;
CREATE TRIGGER ledger_delete BEFORE DELETE ON ledger BEGIN
    SELECT RAISE(ABORT, 'immutable ledger');
END;
CREATE TABLE job (
    task BLOB PRIMARY KEY REFERENCES content(id),
    investigation BLOB NOT NULL REFERENCES content(id),
    parent BLOB REFERENCES job(task),
    state TEXT NOT NULL CHECK(state IN ('queued','running','complete','partial','failed','cancelled')),
    generation INTEGER NOT NULL DEFAULT 0 CHECK(generation >= 0),
    lease_until_ms INTEGER,
    result BLOB REFERENCES content(id),
    CHECK((state = 'running') = (lease_until_ms IS NOT NULL)),
    CHECK((state IN ('complete','partial','failed','cancelled')) = (result IS NOT NULL))
) STRICT, WITHOUT ROWID;
CREATE INDEX job_dispatch ON job(state, lease_until_ms);
CREATE TABLE allocation (
    task BLOB NOT NULL REFERENCES job(task),
    resource TEXT NOT NULL CHECK(resource IN ('cpu_ms','read_bytes','output_bytes','inference_calls','child_tasks')),
    granted INTEGER NOT NULL CHECK(granted >= 0),
    spent INTEGER NOT NULL CHECK(spent >= 0),
    reserved INTEGER NOT NULL CHECK(reserved >= 0 AND reserved <= granted - spent),
    PRIMARY KEY(task, resource)
) STRICT, WITHOUT ROWID;
CREATE TABLE cache (
    computation BLOB PRIMARY KEY CHECK(length(computation) = 32),
    output BLOB NOT NULL REFERENCES content(id)
) STRICT, WITHOUT ROWID;
PRAGMA user_version = 1;
COMMIT;
