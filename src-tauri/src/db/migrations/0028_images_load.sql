-- Images load unless they were switched off. Until 2.2.1 a new installation
-- asked for every message, and mail looked broken. "Never" stays never, and
-- tracking pixels are taken out either way.
UPDATE settings SET value=json_set(value, '$.remoteContentMode', 'allow')
  WHERE key='settings' AND json_extract(value, '$.remoteContentMode')='ask';
