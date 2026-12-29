import { actionCatalog } from '../../keymap/actions';
import { platformWords } from '../../lib/platform';
import type { SettingsTab } from '../../stores/uiStore';
import { settingEntries, type SettingEntry } from './settingsList';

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
    ...settingEntries,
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
