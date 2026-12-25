-- 0017_fts_rows
--
-- An FTS5 table can only look a row up by rowid. The index used to be updated
-- with `WHERE account_id=? AND message_id=?`, which reads the whole index for
-- every stored message and made a first sync quadratic. This table is the
-- indexed key: `id` is the rowid of the message's row in `messages_fts`.
CREATE TABLE fts_rows (
  id         INTEGER PRIMARY KEY,
  account_id TEXT NOT NULL,
  message_id TEXT NOT NULL,
  UNIQUE (account_id, message_id)
);
INSERT OR IGNORE INTO fts_rows (id, account_id, message_id)
  SELECT rowid, account_id, message_id FROM messages_fts;
DELETE FROM messages_fts WHERE rowid NOT IN (SELECT id FROM fts_rows);
