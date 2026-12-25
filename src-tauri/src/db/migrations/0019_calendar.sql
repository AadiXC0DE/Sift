-- 0019_calendar
--
-- Calendars read from a private address. The address is a secret and lives in
-- the system keychain under `calendar:<id>`; it is never a column here.
CREATE TABLE calendars (
  id            TEXT PRIMARY KEY,
  name          TEXT NOT NULL,
  color         TEXT NOT NULL,
  created_at    INTEGER NOT NULL,
  -- What the server said about the copy below, to ask only for changes.
  etag          TEXT,
  last_modified TEXT,
  -- When the copy below was last known to be current, and the last failure.
  fetched_at    INTEGER,
  error         TEXT,
  -- The last good copy (zstd), so the agenda works offline.
  ics_z         BLOB
);

-- What the user answered to an invitation, one row for each answer sent.
CREATE TABLE invite_answers (
  id            INTEGER PRIMARY KEY,
  account_id    TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  uid           TEXT NOT NULL,
  -- Empty for the whole series.
  recurrence_id TEXT NOT NULL DEFAULT '',
  sequence      INTEGER NOT NULL DEFAULT 0,
  answer        TEXT NOT NULL,
  answered_at   INTEGER NOT NULL,
  op_id         INTEGER NOT NULL
);
CREATE INDEX invite_answers_uid_idx ON invite_answers(account_id, uid, recurrence_id);

-- An answer that was taken back before it left was never given, wherever the
-- user cancelled it.
CREATE TRIGGER invite_answer_cancelled AFTER UPDATE OF state ON outbox_ops
WHEN NEW.state='cancelled' AND NEW.kind='send'
BEGIN
  DELETE FROM invite_answers WHERE op_id=NEW.id;
END;
