-- 0027_sorted
--
-- Which conversations belong in an inbox tab that is described in words. One
-- row for a conversation that was looked at. It goes with its message, its
-- conversation and its account.
CREATE TABLE sorted (
  account_id  TEXT NOT NULL,
  thread_id   TEXT NOT NULL,
  -- The message it was decided on, or last asked about. The tab goes on
  -- counting when a newer one arrives, until that was decided on.
  message_id  TEXT NOT NULL,
  -- NULL: in none of these tabs.
  tab_id      TEXT,
  reason      TEXT NOT NULL DEFAULT '',
  -- The user decided, not the AI.
  by_user     INTEGER NOT NULL DEFAULT 0,
  -- How often an answer came back without it. 0 once it is decided.
  tries       INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (account_id, thread_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, thread_id) REFERENCES threads(account_id, id) ON DELETE CASCADE
);
CREATE INDEX sorted_message_idx ON sorted(account_id, message_id);

-- What the user said about a tab: this belongs in it, that doesn't. The newest
-- go along with its description. Only the message is noted here, so nothing of
-- it is left when it is deleted.
CREATE TABLE sort_examples (
  tab_id      TEXT NOT NULL,
  account_id  TEXT NOT NULL,
  thread_id   TEXT NOT NULL,
  message_id  TEXT NOT NULL,
  belongs     INTEGER NOT NULL,
  said_at     INTEGER NOT NULL,
  PRIMARY KEY (account_id, thread_id, tab_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, thread_id) REFERENCES threads(account_id, id) ON DELETE CASCADE
);
CREATE INDEX sort_examples_message_idx ON sort_examples(account_id, message_id);
