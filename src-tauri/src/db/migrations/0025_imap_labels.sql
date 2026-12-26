-- 0025_imap_labels
--
-- Over IMAP a label's row has the id `imap:<name>`, but messages stored the
-- bare name as Gmail writes it, in modified UTF-7. So no label of the user's
-- ever had mail, a count or a search result. `imap_label_id` turns a bare name
-- into the id and leaves everything else as it is; `imap_labels_json` does the
-- same inside a stored JSON document. Both can run any number of times.
--
-- Accounts that sign in with Google have ids of Gmail's own and are left out.
UPDATE OR IGNORE message_labels SET label_id=imap_label_id(label_id)
WHERE label_id<>imap_label_id(label_id)
  AND account_id IN (SELECT id FROM accounts WHERE auth_kind='app_password');
-- What is left had the right id on the same message already.
DELETE FROM message_labels
WHERE label_id<>imap_label_id(label_id)
  AND account_id IN (SELECT id FROM accounts WHERE auth_kind='app_password');

UPDATE messages SET label_ids=imap_labels_json(label_ids)
WHERE label_ids<>imap_labels_json(label_ids)
  AND account_id IN (SELECT id FROM accounts WHERE auth_kind='app_password');
UPDATE threads SET label_ids=imap_labels_json(label_ids)
WHERE label_ids<>imap_labels_json(label_ids)
  AND account_id IN (SELECT id FROM accounts WHERE auth_kind='app_password');
UPDATE mail_rules SET actions_json=imap_labels_json(actions_json)
WHERE account_id IN (SELECT id FROM accounts WHERE auth_kind='app_password');
UPDATE snoozes SET label_id=imap_label_id(label_id), previous_json=imap_labels_json(previous_json)
WHERE account_id IN (SELECT id FROM accounts WHERE auth_kind='app_password');
-- Queued changes, and what undoing them would restore.
UPDATE outbox_ops SET payload=imap_labels_json(payload), previous_state_json=imap_labels_json(previous_state_json)
WHERE kind IN ('modify_labels','rule_apply')
  AND account_id IN (SELECT id FROM accounts WHERE auth_kind='app_password');

-- Without a MODSEQ the next sync compares the flags and labels of every stored
-- message once. Older versions missed a change that was made while they synced.
UPDATE imap_folders SET highestmodseq=NULL;

-- A body that could not be fetched, and when to try again. One bad message must
-- not keep the older ones from being fetched.
CREATE TABLE body_retries (
  account_id TEXT NOT NULL,
  message_id TEXT NOT NULL,
  tries      INTEGER NOT NULL,
  not_before INTEGER NOT NULL,
  PRIMARY KEY (account_id, message_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE
) WITHOUT ROWID;
