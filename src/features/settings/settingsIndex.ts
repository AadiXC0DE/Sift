import { actionCatalog } from '../../keymap/actions';
import { platformWords } from '../../lib/platform';
import type { SettingsTab } from '../../stores/uiStore';

/** One thing that can be set, by the name it has on the page. */
export interface SettingEntry {
  tab: SettingsTab;
  name: string;
  /** Other words people use for it. */
  words?: string;
  /** What to look for on the page, when it isn't the name. */
  at?: string;
}

const entries: SettingEntry[] = [
  { tab: 'General', name: 'Reading pane', words: 'layout split right bottom preview' },
  { tab: 'General', name: 'After archive, go to', words: 'next previous auto advance' },
  { tab: 'General', name: 'Undo send delay', words: 'cancel unsend seconds' },
  { tab: 'General', name: 'Mark as read', words: 'unread open' },
  { tab: 'General', name: 'Send and archive as default' },
  { tab: 'General', name: 'Wake snoozed conversations unread', words: 'snooze reminder' },
  { tab: 'General', name: 'Show codes, parcels, trips and bills', words: 'otp delivery flight invoice' },
  { tab: 'General', name: 'Keep running when the window is closed', words: 'background tray' },
  {
    tab: 'General',
    name: 'Start with the computer',
    words: 'login startup autostart boot',
    at: 'Keep running when the window is closed',
  },
  { tab: 'General', name: 'Sync now', words: 'refresh' },
  { tab: 'Appearance', name: 'Mode', words: 'dark light system night' },
  { tab: 'Appearance', name: 'Themes', words: 'colors colours', at: 'Colors' },
  { tab: 'Appearance', name: 'Accent', words: 'color colour highlight' },
  { tab: 'Appearance', name: 'Font', words: 'typeface inter geist' },
  { tab: 'Appearance', name: 'Density', words: 'compact comfortable rows spacing' },
  { tab: 'Appearance', name: 'Preview in the list', words: 'snippet lines' },
  { tab: 'Appearance', name: 'Size of everything', words: 'zoom scale bigger smaller' },
  { tab: 'Appearance', name: 'Text of messages', words: 'font size larger' },
  { tab: 'Appearance', name: 'Avatars in list', words: 'pictures faces initials' },
  { tab: 'Appearance', name: 'Show logos', words: 'company brand pictures' },
  { tab: 'Appearance', name: 'Dark mode for messages', words: 'night' },
  { tab: 'Shortcuts', name: 'Start from', words: 'gmail superhuman outlook keys preset' },
  { tab: 'Notifications', name: 'Enable notifications', words: 'alerts banner' },
  { tab: 'Notifications', name: 'Notify me about', words: 'alerts everything vip' },
  { tab: 'Notifications', name: 'Hide subject', words: 'private banner' },
  { tab: 'Notifications', name: 'Sound', words: 'mute' },
  { tab: 'Notifications', name: 'Daily brief', words: 'morning summary' },
  { tab: 'Accounts', name: 'Add account', words: 'gmail new sign in' },
  { tab: 'Accounts', name: 'Signatures', words: 'signature address alias send as' },
  { tab: 'Inbox', name: 'Split inbox', words: 'tabs categories newsletters' },
  { tab: 'Calendar', name: 'When you can meet', words: 'hours days offer times' },
  { tab: 'AI', name: 'Connect an AI', words: 'claude chatgpt codex opencode api key local model provider' },
  { tab: 'Privacy', name: 'Remote images', words: 'pictures load block' },
  { tab: 'Privacy', name: 'Remove tracking pixels', words: 'trackers spy opens' },
  { tab: 'Updates', name: 'Check for updates', words: 'version automatically' },
  { tab: 'Advanced', name: 'Keep mail offline', words: 'download history' },
  { tab: 'Advanced', name: 'Space for attachments', words: 'cache disk size' },
  { tab: 'Advanced', name: 'Your setup', words: 'export import backup move' },
  { tab: 'Advanced', name: 'Export diagnostics', words: 'logs bug problem' },
  { tab: 'Advanced', name: 'Reset window layout' },
];

const sectionWords: Partial<Record<SettingsTab, string>> = {
  VIPs: 'important people',
  Rules: 'filters automatic',
  Actions: 'macros own steps',
  Snippets: 'templates canned text',
  Shortcuts: 'keyboard keys hotkeys',
  Storage: 'disk space cache clear',
  Updates: 'version',
  AI: 'assistant',
};

/** How well `query` fits: a name before its other words, a start before a middle. */
function rank(entry: { name: string; words?: string }, query: string): number {
  const name = entry.name.toLowerCase();
  if (name.startsWith(query)) return 4;
  if (name.includes(` ${query}`)) return 3;
  if (` ${entry.words ?? ''}`.includes(` ${query}`)) return 2;
  return name.includes(query) ? 1 : 0;
}

const MOST = 12;

/** Settings, sections and shortcuts by name, best first. A section has no `name` of a row. */
export function findSettings(q: string, tabs: readonly SettingsTab[]): (SettingEntry & { page?: true })[] {
  const query = q.trim().toLowerCase();
  if (!query) return [];
  const all: (SettingEntry & { page?: true })[] = [
    ...tabs.map((tab) => ({ tab, name: tab, words: sectionWords[tab], page: true as const })),
    ...entries,
    { tab: 'Notifications', name: platformWords().badge, words: 'badge count' },
    // A shortcut is wanted less often than a setting of that name.
    ...actionCatalog.map((a) => ({ tab: 'Shortcuts' as const, name: a.title })),
  ];
  return all
    .map((entry, i) => ({ entry, i, r: rank(entry, query) }))
    .filter((x) => x.r > 0)
    .sort((a, b) => b.r - a.r || a.i - b.i)
    .slice(0, MOST)
    .map((x) => x.entry);
}

export const settingEntries: readonly SettingEntry[] = entries;
