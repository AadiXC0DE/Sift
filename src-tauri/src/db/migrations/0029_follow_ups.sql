-- What the user could write to somebody who hasn't answered. One for each
-- conversation, about the message named here; when somebody writes again it no
-- longer counts. Goes with the message, the conversation and the account.
CREATE TABLE follow_ups (
  account_id  TEXT NOT NULL,
  thread_id   TEXT NOT NULL,
  message_id  TEXT NOT NULL,
  -- Empty: nobody owes an answer to that message.
  text        TEXT NOT NULL DEFAULT '',
  -- How often an answer came back without it.
  tries       INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (account_id, thread_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, thread_id) REFERENCES threads(account_id, id) ON DELETE CASCADE
);
CREATE INDEX follow_ups_message_idx ON follow_ups(account_id, message_id);
