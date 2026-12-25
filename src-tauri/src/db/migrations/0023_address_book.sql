-- 0023_address_book
--
-- Who can be suggested when writing an address. Until now nothing filled this
-- table outside the demo mailbox. Everybody the user wrote to counts, by how
-- often. Somebody who only wrote to the user is there too, after all others,
-- unless it was a mailing list or an address that takes no answers.
CREATE VIEW address_book_senders AS
SELECT account_id, id AS message_id, lower(trim(from_email)) AS address,
       nullif(trim(from_name),'') AS name, internal_date AS at
FROM messages
WHERE is_sent_by_me=0 AND is_draft=0 AND from_email LIKE '%_@_%'
  AND list_unsubscribe IS NULL
  AND label_ids NOT LIKE '%"SPAM"%' AND label_ids NOT LIKE '%"TRASH"%'
  AND lower(from_email) NOT LIKE '%noreply%' AND lower(from_email) NOT LIKE '%no_reply%'
  AND lower(from_email) NOT LIKE '%notreply%' AND lower(from_email) NOT LIKE '%not_reply%'
  AND lower(from_email) NOT LIKE 'mailer-daemon@%'
  AND lower(from_email) NOT LIKE '%notification%';

INSERT INTO contacts (account_id, email, name, last_used_at, use_count)
SELECT account_id, address, max(name), max(at), count(*) FROM sent_to
WHERE account_id IN (SELECT id FROM accounts)
GROUP BY account_id, address
ON CONFLICT(account_id, email) DO UPDATE SET
  name=COALESCE(contacts.name, excluded.name),
  last_used_at=max(contacts.last_used_at, excluded.last_used_at),
  use_count=max(contacts.use_count, excluded.use_count);

INSERT INTO contacts (account_id, email, name, last_used_at, use_count)
SELECT account_id, address, max(name), max(at), 0 FROM address_book_senders
WHERE account_id IN (SELECT id FROM accounts)
GROUP BY account_id, address
ON CONFLICT(account_id, email) DO UPDATE SET name=COALESCE(contacts.name, excluded.name)
  WHERE contacts.name IS NULL AND excluded.name IS NOT NULL;

CREATE TRIGGER address_book_sent AFTER INSERT ON sent_to BEGIN
  INSERT INTO contacts (account_id, email, name, last_used_at, use_count)
  VALUES (new.account_id, new.address, new.name, new.at, 1)
  ON CONFLICT(account_id, email) DO UPDATE SET
    name=COALESCE(excluded.name, contacts.name),
    last_used_at=max(contacts.last_used_at, excluded.last_used_at),
    -- Counted, not added to: a message that is stored again is one message.
    use_count=max(1, (SELECT count(*) FROM sent_to s
                      WHERE s.address=new.address AND s.account_id=new.account_id));
END;

CREATE TRIGGER address_book_received AFTER INSERT ON messages
WHEN new.is_sent_by_me=0 AND new.is_draft=0 BEGIN
  INSERT INTO contacts (account_id, email, name, last_used_at, use_count)
  SELECT account_id, address, name, at, 0 FROM address_book_senders
  WHERE account_id=new.account_id AND message_id=new.id
  ON CONFLICT(account_id, email) DO UPDATE SET name=excluded.name
    WHERE contacts.name IS NULL AND excluded.name IS NOT NULL;
END;
