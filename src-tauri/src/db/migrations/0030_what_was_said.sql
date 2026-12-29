-- What the user said they would do, one for each conversation, found in their
-- own newest message there. Goes with the message, the conversation and the
-- account.
CREATE TABLE promises (
  account_id  TEXT NOT NULL,
  thread_id   TEXT NOT NULL,
  message_id  TEXT NOT NULL,
  -- Empty: that message promises nothing.
  text        TEXT NOT NULL DEFAULT '',
  -- YYYY-MM-DD, when a day was named.
  due         TEXT,
  done_at     INTEGER,
  -- How often an answer came back without it.
  tries       INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (account_id, thread_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, thread_id) REFERENCES threads(account_id, id) ON DELETE CASCADE
);
CREATE INDEX promises_message_idx ON promises(account_id, message_id);

-- A follow-up can wait for a day the conversation names, as YYYY-MM-DD.
ALTER TABLE follow_ups ADD COLUMN not_before TEXT;

-- Texts from the AI that the user changed before sending them. They are gone
-- as soon as something was learned from them.
CREATE TABLE changed_drafts (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id  TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  written     TEXT NOT NULL,
  sent        TEXT NOT NULL,
  at          INTEGER NOT NULL
);
CREATE INDEX changed_drafts_account_idx ON changed_drafts(account_id);

-- What was learned: how the user writes, a sentence each. It goes with the
-- account it was learned from; the user's own sentences belong to none.
CREATE TABLE lessons (
  id    INTEGER PRIMARY KEY AUTOINCREMENT,
  text  TEXT NOT NULL UNIQUE COLLATE NOCASE,
  account_id TEXT REFERENCES accounts(id) ON DELETE CASCADE,
  at    INTEGER NOT NULL,
  seen  INTEGER NOT NULL DEFAULT 0
);
