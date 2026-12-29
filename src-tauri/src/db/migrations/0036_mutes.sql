-- Conversations the user has muted: new messages in them skip the inbox. Kept
-- apart from `threads`, whose rows are made again from the messages.
CREATE TABLE mutes (
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  thread_id  TEXT NOT NULL,
  -- The gesture that muted it, so its undo takes this back too.
  gesture_id TEXT NOT NULL,
  muted_at   INTEGER NOT NULL,
  PRIMARY KEY (account_id, thread_id)
) WITHOUT ROWID;
