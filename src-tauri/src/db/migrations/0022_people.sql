-- 0022_people
--
-- What the user wrote down about a person: one note for a person, whatever
-- account their mail is in. The address is in lower case.
CREATE TABLE person_notes (
  address    TEXT PRIMARY KEY,
  note       TEXT NOT NULL,
  updated_at INTEGER NOT NULL
);

-- Mail from one address, newest or oldest first, without going through a year
-- of other mail.
CREATE INDEX messages_from_idx ON messages(lower(from_email), internal_date);

-- Who the user wrote to: a row for everyone in To or Cc of each sent message.
-- In `messages` recipients are lists, which no index can look into.
CREATE TABLE sent_to (
  address    TEXT NOT NULL,
  at         INTEGER NOT NULL,
  account_id TEXT NOT NULL,
  message_id TEXT NOT NULL,
  name       TEXT,
  PRIMARY KEY (address, at, account_id, message_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX sent_to_message_idx ON sent_to(account_id, message_id);
CREATE INDEX sent_to_name_idx ON sent_to(name COLLATE NOCASE) WHERE name IS NOT NULL;

CREATE VIEW sent_recipients AS
SELECT lower(trim(json_extract(p.value,'$.e'))) AS address, m.internal_date AS at,
       m.account_id AS account_id, m.id AS message_id,
       nullif(trim(json_extract(p.value,'$.n')),'') AS name
FROM messages m, (SELECT 1 AS cc UNION ALL SELECT 0) list,
     json_each(CASE WHEN list.cc=1 AND json_valid(m.cc_json) THEN m.cc_json
                    WHEN list.cc=0 AND json_valid(m.to_json) THEN m.to_json ELSE '[]' END) p
WHERE m.is_sent_by_me=1 AND m.is_draft=0
  AND CASE WHEN p.type='object' THEN trim(COALESCE(json_extract(p.value,'$.e'),''))<>'' ELSE 0 END;

INSERT OR IGNORE INTO sent_to (address, at, account_id, message_id, name)
SELECT address, at, account_id, message_id, name FROM sent_recipients;

-- One row each, also for somebody in To and Cc: “OR IGNORE” does not hold
-- inside a trigger of an upsert, where the rule of the outer statement counts.
CREATE TRIGGER sent_to_new AFTER INSERT ON messages
WHEN new.is_sent_by_me=1 AND new.is_draft=0 BEGIN
  INSERT INTO sent_to (address, at, account_id, message_id, name)
  SELECT address, min(at), account_id, message_id, max(name) FROM sent_recipients
  WHERE account_id=new.account_id AND message_id=new.id GROUP BY address;
END;
-- A message is written again on every sync, nearly always as it was.
CREATE TRIGGER sent_to_changed AFTER UPDATE OF to_json, cc_json, internal_date, is_draft, is_sent_by_me ON messages
WHEN (new.is_sent_by_me=1 OR old.is_sent_by_me=1) AND (
  new.to_json<>old.to_json OR new.cc_json<>old.cc_json OR new.internal_date<>old.internal_date
  OR new.is_draft<>old.is_draft OR new.is_sent_by_me<>old.is_sent_by_me) BEGIN
  DELETE FROM sent_to WHERE account_id=new.account_id AND message_id=new.id;
  INSERT INTO sent_to (address, at, account_id, message_id, name)
  SELECT address, min(at), account_id, message_id, max(name) FROM sent_recipients
  WHERE account_id=new.account_id AND message_id=new.id GROUP BY address;
END;
