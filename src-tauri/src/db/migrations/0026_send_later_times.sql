-- 0026_send_later_times
--
-- Until 2.1 a message in Send Later kept its time only as the moment it leaves
-- the queue, like the end of an undo window. An edit keeps the chosen time
-- with the draft, so drafts that are waiting for one get it here. An undo
-- window is never longer than a minute.
UPDATE drafts SET scheduled_at=not_before
WHERE state='queued' AND scheduled_at IS NULL
  AND not_before > (CAST(strftime('%s','now') AS INTEGER) + 60) * 1000;
