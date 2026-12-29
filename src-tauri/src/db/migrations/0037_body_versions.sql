-- Which version of the cleaning made a stored body. What an older one left is
-- fetched again when somebody opens it, not all at once.
ALTER TABLE bodies ADD COLUMN rendered INTEGER NOT NULL DEFAULT 2;
