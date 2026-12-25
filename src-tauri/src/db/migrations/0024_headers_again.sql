-- 0024_headers_again
--
-- Until 2.1 the import kept no recipients and garbled names and subjects that
-- were not written in UTF-8. Stored mail is never fetched twice, so this is
-- the list of what `sync/headers.rs` reads again in the background.
CREATE TABLE headers_to_read (
  account_id TEXT NOT NULL,
  message_id TEXT NOT NULL,
  at         INTEGER NOT NULL,
  PRIMARY KEY (account_id, message_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX headers_to_read_newest_idx ON headers_to_read(account_id, at);

INSERT INTO headers_to_read (account_id, message_id, at)
SELECT account_id, id, internal_date FROM messages
WHERE to_json NOT LIKE '[{%' OR subject LIKE '%=?%?=%'
   OR instr(subject, char(65533))>0 OR instr(COALESCE(from_name,''), char(65533))>0;
