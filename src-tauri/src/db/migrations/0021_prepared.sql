-- 0021_prepared
--
-- What an AI said about new mail before the user looked at it. One row for a
-- conversation, about one message. It goes with its message, its conversation
-- and its account.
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

-- The rows that still apply: until the user writes. When somebody else does,
-- the line and the replies no longer fit, but what waited for the user goes on
-- waiting until the newer message was looked at. `waiting` means: for the user.
CREATE VIEW prepared_now AS
SELECT account_id, thread_id, message_id, needs,
  CASE WHEN newest THEN NULLIF(line,'') END AS line,
  CASE WHEN newest THEN replies ELSE '[]' END AS replies,
  needs IN ('reply','action') AND done_at IS NULL AND (answer_op IS NULL OR EXISTS (
    SELECT 1 FROM outbox_ops o WHERE o.id=answer_op AND o.state IN ('failed','cancelled')
  )) AS waiting
FROM (
  SELECT p.*, NOT EXISTS (
    SELECT 1 FROM messages n
    WHERE n.account_id=p.account_id AND n.thread_id=p.thread_id AND n.is_draft=0
      AND (n.internal_date, n.id) > (m.internal_date, m.id)
  ) AS newest
  FROM prepared p JOIN messages m ON m.account_id=p.account_id AND m.id=p.message_id
  WHERE p.state<>'seen' AND NOT EXISTS (
    SELECT 1 FROM messages n
    WHERE n.account_id=p.account_id AND n.thread_id=p.thread_id AND n.is_draft=0 AND n.is_sent_by_me=1
      AND (n.internal_date, n.id) > (m.internal_date, m.id)
  )
);
