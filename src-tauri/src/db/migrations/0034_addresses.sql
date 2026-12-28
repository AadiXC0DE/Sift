-- 0034_addresses
--
-- The other addresses an account writes from. Its main one, with its name and
-- signature, stays in `accounts`, so nobody's signature moves.
CREATE TABLE addresses (
  account_id     TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  email          TEXT NOT NULL COLLATE NOCASE,
  -- NULL: the name of the account.
  name           TEXT,
  -- NULL: the signature of the main address. Empty: none.
  signature_html TEXT,
  -- For new mail. Without one it is the main address.
  is_default     INTEGER NOT NULL DEFAULT 0,
  -- Gmail names it in its own list, which only "Sign in with Google" can read.
  from_gmail     INTEGER NOT NULL DEFAULT 0,
  -- That list no longer has it.
  gone           INTEGER NOT NULL DEFAULT 0,
  -- What Gmail put in its place in the last message that was sent from it.
  sent_as        TEXT,
  -- The user has heard of that.
  told           INTEGER NOT NULL DEFAULT 0,
  -- When the last message left whose copy in Sent was looked at.
  checked_at     INTEGER NOT NULL DEFAULT 0,
  -- Taken out by the user, or never wanted: it is not suggested again.
  dismissed      INTEGER NOT NULL DEFAULT 0,
  created_at     INTEGER NOT NULL,
  PRIMARY KEY (account_id, email)
);

-- Every address that is the user. Code that asks "is this me?" asks here.
CREATE VIEW own_addresses AS
  SELECT id AS account_id, lower(trim(email)) AS email FROM accounts
  UNION ALL
  SELECT account_id, lower(email) FROM addresses WHERE dismissed=0;

-- Where a message was delivered, for one that names the user in neither To nor
-- Cc: a blind copy, a mailing list, mail forwarded from another address.
ALTER TABLE messages ADD COLUMN delivered_to TEXT;
