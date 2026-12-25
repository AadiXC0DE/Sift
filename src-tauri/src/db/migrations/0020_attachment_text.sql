-- 0020_attachment_text
--
-- What attached files say, for search and for AI. One row for each file that
-- was read, also when nothing could be read, so it is not tried again.
CREATE TABLE attachment_text (
  id            INTEGER PRIMARY KEY,
  account_id    TEXT NOT NULL,
  attachment_id TEXT NOT NULL,
  message_id    TEXT NOT NULL,
  -- 'text', or why there is none: 'empty' (a scan), 'locked' (a password),
  -- 'too_large', 'failed'. 'reading' while it is being read, and 'retrying'
  -- the second time: one that is left over then counts as failed. 'skipped'
  -- for a picture and other files that have no text.
  state         TEXT NOT NULL,
  reader        INTEGER NOT NULL,
  read_at       INTEGER NOT NULL,
  text_z        BLOB,
  UNIQUE (account_id, attachment_id),
  FOREIGN KEY (account_id, attachment_id) REFERENCES attachments(account_id, id) ON DELETE CASCADE
);
CREATE INDEX attachment_text_message_idx ON attachment_text(account_id, message_id);

-- The index alone: the words themselves are in `text_z`, compressed.
CREATE VIRTUAL TABLE attachment_fts USING fts5(
  text, content='', contentless_delete=1,
  tokenize='unicode61 remove_diacritics 2', prefix='2 3'
);
-- Messages and accounts take their files with them, and those their words.
CREATE TRIGGER attachment_text_gone AFTER DELETE ON attachment_text BEGIN
  DELETE FROM attachment_fts WHERE rowid=old.id;
END;

-- The files on this computer, without going through every stored file.
CREATE INDEX attachments_local_idx ON attachments(account_id, id) WHERE cache_state IN ('ready','unverified');
