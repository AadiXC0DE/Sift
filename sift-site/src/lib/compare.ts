/**
 * How Sift compares, for the front page and /compare. Every cell about another
 * app comes from that app's own pages, read on `CHECKED`. What they don't say
 * is written as such.
 */
export const CHECKED = '26 December 2026';

export const apps = ['Sift', 'Superhuman', 'Shortwave', 'Slashy', 'Gmail on the web'] as const;

export interface Row {
  what: string;
  /** One for each app, in that order. */
  cells: [string, string, string, string, string];
  /** Where Sift is behind, said as plainly as where it is ahead. */
  behind?: boolean;
  short?: boolean;
}

export const rows: Row[] = [
  {
    what: 'Price',
    cells: ['Free', 'From $25 a month, AI drafts from $33', 'From $30 a month', '$25 to $30 a month', 'Free'],
    short: true,
  },
  {
    what: 'Where your mail is',
    cells: [
      'On your computer, and in Gmail',
      'Also on their servers',
      'Also on their servers',
      'Also on their servers',
      'At Google',
    ],
    short: true,
  },
  {
    what: 'Whose AI',
    cells: [
      'Yours: ChatGPT or Claude plan, API key, OpenCode or a local model',
      'Theirs',
      'Theirs',
      'Theirs, or yours in the chat',
      'Google’s',
    ],
    short: true,
  },
  {
    what: 'Computers',
    cells: ['Mac, Windows, Linux', 'Mac, Windows', 'Mac, Windows', 'Mac, Windows in beta', 'Any browser'],
    short: true,
  },
  {
    what: 'Without a connection',
    cells: [
      'Read, search, write, sort',
      'Yes',
      'Not stated',
      'Read, write, sort; no search',
      'In Chrome, up to 90 days of mail',
    ],
    short: true,
  },
  {
    what: 'Tells you who opened your mail',
    cells: ['No, on purpose. It removes such trackers', 'Yes', 'Yes', 'Yes', 'Only on work accounts'],
    short: true,
  },
  {
    what: 'Source code',
    cells: ['Open, MIT', 'Closed', 'Closed', 'Closed', 'Closed'],
    short: true,
  },
  {
    what: 'Phone app',
    cells: ['No', 'iPhone, Android', 'iPhone, Android', 'iPhone', 'iPhone, Android'],
    behind: true,
    short: true,
  },
  {
    what: 'For teams',
    cells: ['No', 'Shared comments', 'Shared comments, assigning', 'Yes', 'No'],
    behind: true,
    short: true,
  },
  {
    what: 'Mail other than Gmail',
    cells: ['No', 'Outlook', 'No', 'Outlook', 'In the phone app'],
    behind: true,
  },
  {
    what: 'Your own AI labels',
    cells: ['Tabs, described in words', 'Yes, on Business', '3 to 50, by plan', 'Yes', 'No'],
  },
  {
    what: 'Change the shortcuts',
    cells: ['Every one', 'No', 'Not stated', 'No', 'With a setting'],
  },
];

export const sources: { app: string; links: [string, string][] }[] = [
  {
    app: 'Superhuman',
    links: [
      ['Plans', 'https://superhuman.com/plans/mail'],
      ['Offline access', 'https://help.superhuman.com/hc/en-us/articles/46005499629325-Offline-Access'],
      ['Devices', 'https://blog.superhuman.com/superhuman-now-works-wherever-you-do/'],
      [
        'Shortcuts',
        'https://help.superhuman.com/hc/en-us/articles/46005701270541-Keyboard-Shortcuts-in-Superhuman-Mail',
      ],
    ],
  },
  {
    app: 'Shortwave',
    links: [
      ['Pricing', 'https://www.shortwave.com/pricing'],
      ['Download', 'https://www.shortwave.com/download'],
      ['Desktop questions', 'https://shortwave.com/docs/references/faq/desktop'],
    ],
  },
  {
    app: 'Slashy',
    links: [
      ['Pricing', 'https://www.slashy.com/pricing'],
      ['Questions', 'https://help.slashy.com/troubleshooting/faq.md'],
      ['Your own AI', 'https://help.slashy.com/features/ai-agent/codex.md'],
      ['Shortcuts', 'https://help.slashy.com/how-to-guides/keyboard-shortcuts.md'],
    ],
  },
  {
    app: 'Gmail',
    links: [['Offline', 'https://support.google.com/mail/answer/1306849?hl=en']],
  },
];
