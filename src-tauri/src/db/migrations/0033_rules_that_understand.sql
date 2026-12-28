-- 0033_rules_that_understand
--
-- A rule can have a condition in words, which the AI the user connected
-- decides. The words are one more condition in `mail_rules.conditions_json`
-- ({"field":"about","op":"means"}), so a rule stays one row. Everything here
-- goes with its message, its conversation, its account and its rule.

-- New mail that passed the exact conditions of such a rule and waits for the
-- answer to the one in words. The row goes when it is answered.
CREATE TABLE rule_asks (
  account_id  TEXT NOT NULL,
  message_id  TEXT NOT NULL,
  thread_id   TEXT NOT NULL,
  rule_id     TEXT NOT NULL,
  -- How often an answer came back without it.
  tries       INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (account_id, message_id, rule_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, thread_id) REFERENCES threads(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, rule_id) REFERENCES mail_rules(account_id, id) ON DELETE CASCADE
);

-- What the user said when a rule was tried: this fits, that doesn't. Only the
-- message is noted, so nothing of it is left when it is deleted.
CREATE TABLE rule_examples (
  account_id  TEXT NOT NULL,
  rule_id     TEXT NOT NULL,
  thread_id   TEXT NOT NULL,
  message_id  TEXT NOT NULL,
  fits        INTEGER NOT NULL,
  said_at     INTEGER NOT NULL,
  PRIMARY KEY (account_id, rule_id, thread_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, thread_id) REFERENCES threads(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, rule_id) REFERENCES mail_rules(account_id, id) ON DELETE CASCADE
);
CREATE INDEX rule_examples_message_idx ON rule_examples(account_id, message_id);

-- What a rule did to a message, for ninety days.
CREATE TABLE rule_log (
  id          INTEGER PRIMARY KEY,
  account_id  TEXT NOT NULL,
  rule_id     TEXT NOT NULL,
  message_id  TEXT NOT NULL,
  thread_id   TEXT NOT NULL,
  at          INTEGER NOT NULL,
  -- [{"kind":"addLabel","label":"Invoices"},{"kind":"archive","not":"why not"}]
  did         TEXT NOT NULL,
  reason      TEXT NOT NULL DEFAULT '',
  -- The reason is an AI's, made from the message.
  by_ai       INTEGER NOT NULL DEFAULT 0,
  -- The undo group of its operations in the outbox.
  gesture     TEXT NOT NULL,
  undone_at   INTEGER,
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, thread_id) REFERENCES threads(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, rule_id) REFERENCES mail_rules(account_id, id) ON DELETE CASCADE
);
CREATE INDEX rule_log_rule_idx ON rule_log(account_id, rule_id, at);
CREATE INDEX rule_log_thread_idx ON rule_log(account_id, thread_id);
CREATE INDEX rule_log_message_idx ON rule_log(account_id, message_id);
CREATE INDEX rule_log_at_idx ON rule_log(at);

-- A reply a rule was told to have ready. It counts until somebody writes again.
CREATE TABLE rule_replies (
  account_id  TEXT NOT NULL,
  thread_id   TEXT NOT NULL,
  rule_id     TEXT NOT NULL,
  message_id  TEXT NOT NULL,
  -- Empty until it is written.
  text        TEXT NOT NULL DEFAULT '',
  tries       INTEGER NOT NULL DEFAULT 0,
  -- The rule archived the conversation itself, so that doesn't settle it.
  archived    INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (account_id, thread_id, rule_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, thread_id) REFERENCES threads(account_id, id) ON DELETE CASCADE,
  FOREIGN KEY (account_id, rule_id) REFERENCES mail_rules(account_id, id) ON DELETE CASCADE
);
CREATE INDEX rule_replies_message_idx ON rule_replies(account_id, message_id);

-- The log asks for the operations of single gestures.
CREATE INDEX IF NOT EXISTS outbox_ops_undo_idx ON outbox_ops(undo_group) WHERE undo_group IS NOT NULL;
