-- 0031_faces
--
-- The logos of organizations that write to the user, from their own sites.
-- One row for each site that was asked, also when it had none.
CREATE TABLE faces (
  domain   TEXT PRIMARY KEY,
  -- 96 pixels square, drawn by Sift. NULL when there is none to show.
  png      BLOB,
  look     TEXT NOT NULL DEFAULT '',
  likeness BLOB,
  -- The oldest mail that is surely from them.
  since    INTEGER NOT NULL,
  tried_at INTEGER NOT NULL,
  found    INTEGER NOT NULL
);

-- Mail read over IMAP was stored without what Gmail found out about its
-- sender. `sync/headers.rs` reads that again in the background, the newest
-- first. A year is what people scroll through.
INSERT OR IGNORE INTO headers_to_read (account_id, message_id, at)
SELECT account_id, id, internal_date FROM messages
WHERE auth_results IS NULL AND is_sent_by_me=0 AND is_draft=0
  AND internal_date > (SELECT COALESCE(max(internal_date),0) FROM messages) - 365*86400000;
