-- 0035_quick_lists_and_searches
--
-- With 100,000 messages the page of a label, the numbers in the sidebar and
-- every search read the whole mailbox. Triggers keep what follows, so it can't
-- differ from what it is made of.

-- The labels of each conversation, in the order of a list.
CREATE TABLE thread_labels (
  account_id TEXT NOT NULL,
  label_id   TEXT NOT NULL,
  at         INTEGER NOT NULL,
  thread_id  TEXT NOT NULL,
  unread     INTEGER NOT NULL,
  -- In Trash or Spam as a whole. Most lists leave that out.
  away       INTEGER NOT NULL,
  PRIMARY KEY (account_id, label_id, away, at, thread_id)
) WITHOUT ROWID;
CREATE INDEX thread_labels_thread_idx ON thread_labels(account_id, thread_id);

INSERT OR IGNORE INTO thread_labels (account_id, label_id, at, thread_id, unread, away)
SELECT t.account_id, l.value, t.last_message_at, t.id, t.unread_count>0, t.in_trash OR t.in_spam
FROM threads t, json_each(t.label_ids) l;

CREATE TRIGGER thread_labels_new AFTER INSERT ON threads BEGIN
  INSERT OR IGNORE INTO thread_labels (account_id, label_id, at, thread_id, unread, away)
  SELECT new.account_id, l.value, new.last_message_at, new.id, new.unread_count>0, new.in_trash OR new.in_spam
  FROM json_each(new.label_ids) l;
END;
CREATE TRIGGER thread_labels_changed AFTER UPDATE OF label_ids, last_message_at, unread_count, in_trash, in_spam ON threads
WHEN new.label_ids<>old.label_ids OR new.last_message_at<>old.last_message_at
  OR (new.unread_count>0)<>(old.unread_count>0) OR (new.in_trash OR new.in_spam)<>(old.in_trash OR old.in_spam) BEGIN
  DELETE FROM thread_labels WHERE account_id=old.account_id AND thread_id=old.id;
  INSERT OR IGNORE INTO thread_labels (account_id, label_id, at, thread_id, unread, away)
  SELECT new.account_id, l.value, new.last_message_at, new.id, new.unread_count>0, new.in_trash OR new.in_spam
  FROM json_each(new.label_ids) l;
END;
CREATE TRIGGER thread_labels_gone AFTER DELETE ON threads BEGIN
  DELETE FROM thread_labels WHERE account_id=old.account_id AND thread_id=old.id;
END;

-- How many there are of each, for the sidebar. Not counting Trash and Spam.
CREATE TABLE label_counts (
  account_id TEXT NOT NULL,
  label_id   TEXT NOT NULL,
  total      INTEGER NOT NULL,
  unread     INTEGER NOT NULL,
  PRIMARY KEY (account_id, label_id)
) WITHOUT ROWID;
INSERT INTO label_counts (account_id, label_id, total, unread)
SELECT account_id, label_id, count(*), sum(unread) FROM thread_labels WHERE away=0 GROUP BY account_id, label_id;
CREATE TRIGGER label_counts_up AFTER INSERT ON thread_labels WHEN new.away=0 BEGIN
  INSERT INTO label_counts (account_id, label_id, total, unread) VALUES (new.account_id, new.label_id, 1, new.unread)
  ON CONFLICT (account_id, label_id) DO UPDATE SET total=total+1, unread=unread+excluded.unread;
END;
CREATE TRIGGER label_counts_down AFTER DELETE ON thread_labels WHEN old.away=0 BEGIN
  UPDATE label_counts SET total=total-1, unread=unread-old.unread
  WHERE account_id=old.account_id AND label_id=old.label_id;
END;

-- What is unread in the inbox, for that list and for the numbers on the tabs,
-- which need no more of a conversation than what is in here.
CREATE INDEX threads_inbox_unread_idx ON threads(account_id, last_message_at, in_trash, in_spam, snoozed_until, split, id, unread_count)
  WHERE in_inbox=1 AND unread_count>0;

-- What the user wrote, for the question which of it nobody answered.
CREATE INDEX messages_mine_idx ON messages(account_id, internal_date) WHERE is_sent_by_me=1 AND is_draft=0;

-- Names, addresses and subjects by any three letters in a row: "berg" finds
-- Goldberg. `rowid` is the id in `fts_rows`, as in `messages_fts`.
CREATE VIRTUAL TABLE names_fts USING fts5(
  subject, sender, recipients, copied,
  tokenize='trigram remove_diacritics 1', content='', contentless_delete=1
);
CREATE VIEW message_names AS
SELECT f.id AS id, m.account_id AS account_id, m.id AS message_id, m.subject AS subject,
  COALESCE(m.from_name,'') || ' ' || COALESCE(m.from_email,'') AS sender,
  (SELECT group_concat(COALESCE(p.value->>'n','') || ' ' || COALESCE(p.value->>'e',''), char(10))
   FROM json_each(CASE WHEN json_valid(m.to_json) THEN m.to_json ELSE '[]' END) p WHERE p.type='object') AS recipients,
  (SELECT group_concat(COALESCE(p.value->>'n','') || ' ' || COALESCE(p.value->>'e',''), char(10))
   FROM json_each(CASE WHEN json_valid(m.cc_json) THEN m.cc_json ELSE '[]' END) p WHERE p.type='object') AS copied
FROM fts_rows f JOIN messages m ON m.account_id=f.account_id AND m.id=f.message_id;

INSERT INTO names_fts (rowid, subject, sender, recipients, copied)
SELECT id, subject, sender, recipients, copied FROM message_names;

-- From a conversation straight to what the full-text indexes know of it.
-- Deleting for good used to leave these behind.
DELETE FROM messages_fts WHERE rowid IN (SELECT f.id FROM fts_rows f
  WHERE NOT EXISTS (SELECT 1 FROM messages m WHERE m.account_id=f.account_id AND m.id=f.message_id));
DELETE FROM fts_rows WHERE NOT EXISTS (
  SELECT 1 FROM messages m WHERE m.account_id=fts_rows.account_id AND m.id=fts_rows.message_id);
ALTER TABLE fts_rows ADD COLUMN thread_id TEXT NOT NULL DEFAULT '';
UPDATE fts_rows SET thread_id=COALESCE(
  (SELECT m.thread_id FROM messages m WHERE m.account_id=fts_rows.account_id AND m.id=fts_rows.message_id), '');
CREATE INDEX fts_rows_thread_idx ON fts_rows(account_id, thread_id, id);

CREATE TRIGGER names_new AFTER INSERT ON fts_rows BEGIN
  UPDATE fts_rows SET thread_id=COALESCE(
    (SELECT m.thread_id FROM messages m WHERE m.account_id=new.account_id AND m.id=new.message_id), '') WHERE id=new.id;
  INSERT INTO names_fts (rowid, subject, sender, recipients, copied)
  SELECT id, subject, sender, recipients, copied FROM message_names WHERE id=new.id;
END;
CREATE TRIGGER names_changed AFTER UPDATE OF subject, from_name, from_email, to_json, cc_json ON messages
WHEN new.subject<>old.subject OR new.from_name IS NOT old.from_name OR new.from_email IS NOT old.from_email
  OR new.to_json<>old.to_json OR new.cc_json<>old.cc_json BEGIN
  INSERT OR REPLACE INTO names_fts (rowid, subject, sender, recipients, copied)
  SELECT n.id, n.subject, n.sender, n.recipients, n.copied FROM message_names n
  WHERE n.id=(SELECT id FROM fts_rows WHERE account_id=new.account_id AND message_id=new.id);
END;
CREATE TRIGGER names_moved AFTER UPDATE OF thread_id ON messages WHEN new.thread_id<>old.thread_id BEGIN
  UPDATE fts_rows SET thread_id=new.thread_id WHERE account_id=new.account_id AND message_id=new.id;
END;
CREATE TRIGGER names_gone AFTER DELETE ON fts_rows BEGIN
  DELETE FROM names_fts WHERE rowid=old.id;
END;

-- What SQLite should expect. Without this it takes every index to be equally
-- good, so "the mail of this account" looked as narrow to it as "this
-- conversation", and storing one message went through the whole inbox. The
-- numbers are those of a mailbox with 100,000 messages; tables that stay small
-- are given a small one. They are the same for everybody, and so are the plans.
ANALYZE schema_version;
DELETE FROM sqlite_stat1;
INSERT INTO sqlite_stat1 (tbl, idx, stat) VALUES
  ('accounts', 'sqlite_autoindex_accounts_1', '3 1'),
  ('accounts', 'sqlite_autoindex_accounts_2', '3 1'),
  ('labels', 'sqlite_autoindex_labels_1', '96 32 1'),
  ('threads', 'sqlite_autoindex_threads_1', '74000 24000 1'),
  ('threads', 'threads_inbox_idx', '74000 24000 12000 1'),
  ('threads', 'threads_last_idx', '74000 24000 1'),
  ('threads', 'threads_snooze_idx', '200 70'),
  ('threads', 'threads_starred_idx', '74000 24000 12000 1'),
  ('threads', 'threads_snooze_order_idx', '200 70 10 1'),
  ('threads', 'threads_split_idx', '24000 8300 2700 1'),
  ('threads', 'threads_inbox_unread_idx', '9500 3100 1 1 1 1 1 1 1'),
  ('contacts', 'sqlite_autoindex_contacts_1', '8100 2700 1'),
  ('outbox_ops', 'outbox_pending_idx', '200 70 10 1 1'),
  ('outbox_ops', 'outbox_operation_key', '200 70'),
  ('outbox_ops', 'outbox_dependency_idx', '200 70'),
  ('outbox_ops', 'outbox_sweep_idx', '200 70 10'),
  ('outbox_ops', 'outbox_ops_undo_idx', '200 70'),
  ('snoozes', 'sqlite_autoindex_snoozes_1', '200 70 1'),
  ('snoozes', 'snoozes_due_idx', '200 70'),
  ('settings', 'sqlite_autoindex_settings_1', '200 1'),
  ('sync_log', NULL, '200'),
  ('imap_folders', 'sqlite_autoindex_imap_folders_1', '3 1 1'),
  ('imap_uids', 'sqlite_autoindex_imap_uids_1', '100000 33000 33000 1'),
  ('imap_uids', 'imap_uids_by_message', '100000 33000 1'),
  ('messages', 'sqlite_autoindex_messages_1', '100000 33000 1'),
  ('messages', 'messages_thread_idx', '100000 33000 2 1'),
  ('messages', 'messages_body_state_idx', '100000 33000 33000 1'),
  ('messages', 'messages_account_date_idx', '100000 33000 1'),
  ('messages', 'messages_unread_date_idx', '100000 33000 16000 1'),
  ('messages', 'messages_attachment_date_idx', '100000 33000 16000 1'),
  ('messages', 'messages_from_idx', '100000 16 1'),
  ('message_labels', 'sqlite_autoindex_message_labels_1', '100000 35000 2 1'),
  ('message_labels', 'message_labels_label_idx', '100000 35000 1100 1'),
  ('bodies', 'sqlite_autoindex_bodies_1', '100000 33000 1'),
  ('attachments', 'sqlite_autoindex_attachments_1', '9800 3200 1'),
  ('attachments', 'attachments_msg_idx', '9800 3200 1'),
  ('attachments', 'attachments_msg_part_uidx', '9800 3200 1 1'),
  ('attachments', 'attachments_lru_idx', '200 70'),
  ('attachments', 'attachments_pinned_idx', '200 70 10'),
  ('attachments', 'attachments_local_idx', '9800 3200 1'),
  ('sender_prefs', 'sqlite_autoindex_sender_prefs_1', '200 70 1'),
  ('saved_searches', 'sqlite_autoindex_saved_searches_1', '200 1'),
  ('reminders', 'sqlite_autoindex_reminders_1', '200 70 1'),
  ('reminders', 'reminders_due_idx', '200 70'),
  ('mail_rules', 'sqlite_autoindex_mail_rules_1', '200 70 1'),
  ('mail_rules', 'mail_rules_order_idx', '200 70 10 1 1'),
  ('rule_applications', 'sqlite_autoindex_rule_applications_1', '200 70 10 1 1'),
  ('rule_applications', 'rule_applications_msg_idx', '200 70 10'),
  ('rule_queue', 'sqlite_autoindex_rule_queue_1', '200 70 1'),
  ('rule_queue', 'rule_queue_order_idx', '200 70 10 1'),
  ('vip_senders', 'sqlite_autoindex_vip_senders_1', '200 70 1'),
  ('notify_log', 'sqlite_autoindex_notify_log_1', '200 70 1'),
  ('notify_log', 'notify_log_sweep_idx', '200 70'),
  ('message_raw', 'sqlite_autoindex_message_raw_1', '200 70 1'),
  ('message_raw', 'message_raw_lru_idx', '200 70'),
  ('fts_rows', 'sqlite_autoindex_fts_rows_1', '100000 33000 1'),
  ('fts_rows', 'fts_rows_thread_idx', '100000 33000 2 1'),
  ('calendars', 'sqlite_autoindex_calendars_1', '200 1'),
  ('invite_answers', 'invite_answers_uid_idx', '200 70 10 1'),
  ('attachment_text', 'sqlite_autoindex_attachment_text_1', '9800 3200 1'),
  ('attachment_text', 'attachment_text_message_idx', '9800 3200 1'),
  ('prepared', 'sqlite_autoindex_prepared_1', '1500 500 1'),
  ('prepared', 'prepared_message_idx', '1500 500 1'),
  ('person_notes', 'sqlite_autoindex_person_notes_1', '200 1'),
  ('sent_to', 'sent_to', '10000 3 1 1 1'),
  ('sent_to', 'sent_to_message_idx', '10000 3400 1'),
  ('sent_to', 'sent_to_name_idx', '10000 12'),
  ('headers_to_read', 'headers_to_read', '200 70 1'),
  ('headers_to_read', 'headers_to_read_newest_idx', '200 70 10'),
  ('body_retries', 'body_retries', '200 70 1'),
  ('sorted', 'sqlite_autoindex_sorted_1', '1500 500 1'),
  ('sorted', 'sorted_message_idx', '1500 500 1'),
  ('sort_examples', 'sqlite_autoindex_sort_examples_1', '200 70 10 1'),
  ('sort_examples', 'sort_examples_message_idx', '200 70 10'),
  ('follow_ups', 'sqlite_autoindex_follow_ups_1', '200 70 1'),
  ('follow_ups', 'follow_ups_message_idx', '200 70 10'),
  ('promises', 'sqlite_autoindex_promises_1', '200 70 1'),
  ('promises', 'promises_message_idx', '200 70 10'),
  ('lessons', 'sqlite_autoindex_lessons_1', '200 1'),
  ('faces', 'sqlite_autoindex_faces_1', '40 1'),
  ('facts', 'facts', '5100 1700 1 1'),
  ('facts', 'facts_until_idx', '5100 1200 1'),
  ('facts', 'facts_key_idx', '200 70 10 1'),
  ('facts_read', 'facts_read', '86000 28000 1'),
  ('facts_read', 'facts_more_idx', '200 70'),
  ('rule_asks', 'sqlite_autoindex_rule_asks_1', '200 70 10 1'),
  ('rule_examples', 'sqlite_autoindex_rule_examples_1', '200 70 10 1'),
  ('rule_examples', 'rule_examples_message_idx', '200 70 10'),
  ('rule_log', 'rule_log_rule_idx', '200 70 10 1'),
  ('rule_log', 'rule_log_thread_idx', '200 70 10'),
  ('rule_log', 'rule_log_message_idx', '200 70 10'),
  ('rule_log', 'rule_log_at_idx', '200 70'),
  ('rule_replies', 'sqlite_autoindex_rule_replies_1', '200 70 10 1'),
  ('rule_replies', 'rule_replies_message_idx', '200 70 10'),
  ('addresses', 'sqlite_autoindex_addresses_1', '200 70 1'),
  ('thread_labels', 'thread_labels', '99000 33000 1100 570 1 1'),
  ('thread_labels', 'thread_labels_thread_idx', '99000 33000 2'),
  ('label_counts', 'label_counts', '90 30 1');
