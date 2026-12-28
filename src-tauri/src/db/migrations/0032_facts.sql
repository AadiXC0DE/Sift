-- What a message says that somebody needs: a code, a parcel, a trip, a booking
-- or a bill. Goes with the message.
CREATE TABLE facts (
  account_id  TEXT NOT NULL,
  message_id  TEXT NOT NULL,
  n           INTEGER NOT NULL,
  -- 'code', 'parcel', 'trip', 'booking' or 'bill'.
  kind        TEXT NOT NULL,
  -- The same in every message about the same thing, such as its number.
  key         TEXT,
  -- When it is over, in milliseconds. A first sieve; see `at_hand/store.rs`.
  until       INTEGER,
  data        TEXT NOT NULL,
  PRIMARY KEY (account_id, message_id, n),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX facts_until_idx ON facts(kind, until);
CREATE INDEX facts_key_idx ON facts(account_id, kind, key) WHERE key IS NOT NULL;

-- Which messages were read, also those that say nothing of the kind.
CREATE TABLE facts_read (
  account_id  TEXT NOT NULL,
  message_id  TEXT NOT NULL,
  -- The rules that read it. Better ones read it again.
  version     INTEGER NOT NULL,
  -- The markup that came with it, compressed: it is not in the stored body.
  markup      BLOB,
  -- Gmail has more to read than there is here.
  more        INTEGER NOT NULL DEFAULT 0,
  -- The user said the card is wrong.
  hidden      INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (account_id, message_id),
  FOREIGN KEY (account_id, message_id) REFERENCES messages(account_id, id) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX facts_more_idx ON facts_read(account_id) WHERE more=1;
