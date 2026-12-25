-- 0021_prepared
--
-- What an AI said about new mail before the user looked at it. One row for a
-- conversation, about one message: when a newer one arrives the row no longer
-- applies. It goes with its message, its conversation and its account.
CREATE TABLE prepared (
  account_id  TEXT NOT NULL,
  thread_id   TEXT NOT NULL,
  message_id  TEXT NOT NULL,
  -- 'waiting' to be prepared, 'ready', or 'seen': only marked as done.
  state       TEXT NOT NULL,
  line        TEXT NOT NULL DEFAULT '',
  -- 'reply', 'action' or 'nothing'.
  needs       TEXT NOT NULL DEFAULT 'nothing',
  replies     TEXT NOT NULL DEFAULT '[]',
  -- How often an answer came back without it.
  tries       INTEGER NOT NULL DEFAULT 0,
  -- The user said it needs nothing more from them.
  done_at     INTEGER,
  -- The message with which the user answered. It counts from the moment it is
  -- queued, and also when it went to another conversation, as an answer to an
  -- invitation does.
  answer_op   INTEGER,
  PRIMARY KEY (account_id, thread_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, thread_id) REFERENCES threads(account_id, id) ON DELETE CASCADE
);
CREATE INDEX prepared_message_idx ON prepared(account_id, message_id);

-- The rows that still apply. `waiting` means: for the user.
CREATE VIEW prepared_now AS
SELECT p.account_id, p.thread_id, p.message_id, p.line, p.needs, p.replies,
  p.needs IN ('reply','action') AND p.done_at IS NULL AND (p.answer_op IS NULL OR EXISTS (
    SELECT 1 FROM outbox_ops o WHERE o.id=p.answer_op AND o.state IN ('failed','cancelled')
  )) AS waiting
FROM prepared p
WHERE p.state='ready' AND p.message_id=(
  SELECT m.id FROM messages m
  WHERE m.account_id=p.account_id AND m.thread_id=p.thread_id AND m.is_draft=0
  ORDER BY m.internal_date DESC, m.id DESC LIMIT 1
);
