-- 0018_split_and_followups
--
-- Split inbox. Each conversation gets one of three splits, decided from what
-- is already stored: its newest message from somebody else, and whether the
-- user ever answered. The view is the only definition of the rule; the stored
-- column keeps the list query an indexed lookup.
ALTER TABLE threads ADD COLUMN split TEXT NOT NULL DEFAULT 'people';

CREATE VIEW thread_splits AS
SELECT t.account_id AS account_id, t.id AS thread_id,
  CASE
    -- Somebody the user writes back to is a person, whatever their address.
    WHEN EXISTS (
      SELECT 1 FROM messages s
      WHERE s.account_id=t.account_id AND s.thread_id=t.id AND s.is_sent_by_me=1 AND s.is_draft=0
    ) THEN 'people'
    ELSE COALESCE((
      SELECT CASE
        WHEN name LIKE '%notif%' OR name LIKE '%alert%' OR name LIKE 'security%'
          OR name LIKE 'mailer-daemon%' OR name LIKE 'postmaster%' THEN 'notifications'
        WHEN listed THEN 'newsletters'
        WHEN name LIKE '%noreply%' OR name LIKE '%no-reply%' OR name LIKE '%no_reply%'
          OR name LIKE '%donotreply%' OR name LIKE '%do-not-reply%' OR name LIKE 'auto-confirm%'
          THEN 'notifications'
        ELSE 'people'
      END
      FROM (
        SELECT lower(substr(COALESCE(m.from_email,''), 1, instr(COALESCE(m.from_email,'') || '@', '@') - 1)) AS name,
               COALESCE(m.list_unsubscribe,'') <> '' AS listed
        FROM messages m
        WHERE m.account_id=t.account_id AND m.thread_id=t.id AND m.is_draft=0
        ORDER BY m.internal_date DESC LIMIT 1
      )
    ), 'people')
  END AS split
FROM threads t;

UPDATE threads SET split = (
  SELECT v.split FROM thread_splits v WHERE v.account_id=threads.account_id AND v.thread_id=threads.id
);
CREATE INDEX threads_split_idx ON threads(account_id, split, last_message_at) WHERE in_inbox=1;

-- Follow-ups: a reminder that completes itself when somebody answers first.
ALTER TABLE reminders ADD COLUMN until_reply INTEGER NOT NULL DEFAULT 0;
