import { pauseEnd, pauseNotifications } from '../notifications/pause';
import { api } from '../../app/ipc/commands';
import { runGlobalAction } from '../../app/useGlobalShortcuts';
import { SUMMARIZE, useAi } from '../ai/aiStore';
import { newestCode } from '../at-hand/store';
import { ABOUT_SENDER } from '../people/personStore';
import { hasCalendar, useCalendar } from '../calendar/calendarStore';
import { showsForYou } from '../prepared/state';
import { useUi as ui } from '../../stores/uiStore';
import { places, showPlace, tabFromSearch, useTabs } from '../tabs/tabsStore';
import { useAccounts } from '../../stores/accountsStore';
import { useLabels } from '../../stores/labelsStore';
import { useSettings } from '../../stores/settingsStore';
import { SETTINGS_TABS, useUi } from '../../stores/uiStore';
import { useView } from '../../stores/viewStore';

export interface Command {
  id: string;
  title: string;
  section: string;
  /** Keymap id (`list:archive`); the palette shows whatever it is bound to. */
  binding?: string;
  when: () => boolean;
  run: () => void | Promise<void>;
}

const regs = new Map<string, Command>();
const providers: (() => Command[])[] = [];

export function registerCommand(c: Command): void {
  regs.set(c.id, c);
}

/** Commands that depend on live data, such as one per account or label. */
export function registerCommandProvider(provide: () => Command[]): void {
  providers.push(provide);
}

export function allCommands(): Command[] {
  return [...regs.values(), ...providers.flatMap((provide) => provide())].filter((c) => {
    try {
      return c.when();
    } catch {
      return false;
    }
  });
}

export function filterCommands(q: string): Command[] {
  const query = q.toLowerCase();
  const cmds = allCommands();
  if (!query) return cmds;
  // fuzzy: subsequence score, prefix bonus
  const found = cmds
    .map((c) => ({
      c,
      s: Math.max(
        score(c.title.toLowerCase(), query),
        score(`${c.section} ${c.title}`.toLowerCase(), query) / 2,
      ),
    }))
    .filter((x) => x.s > 0)
    .sort((a, b) => b.s - a.s);
  // Letters found here and there count only when nothing has them together.
  const whole = found.filter((x) => x.s > SCATTERED);
  return (whole.length ? whole : found).map((x) => x.c);
}

/** The most that letters scattered across a name can score. */
const SCATTERED = 90;

function score(title: string, q: string): number {
  if (title === q) return 1000;
  if (title.startsWith(q)) return 500 + q.length;
  // A word that starts with the query beats letters scattered across the title.
  if (title.includes(` ${q}`)) return 400;
  if (title.includes(q)) return 200;
  // subsequence
  let ti = 0,
    qi = 0,
    s = 0;
  while (ti < title.length && qi < q.length) {
    if (title[ti] === q[qi]) {
      s += 10 - Math.min(9, ti - qi);
      qi++;
    }
    ti++;
  }
  return qi === q.length ? Math.min(SCATTERED, Math.max(1, s)) : 0;
}

// App commands come from the same action list and runner as the keyboard, so a
// command can never exist in one and do nothing in the other.
const APP_COMMANDS: Record<string, string> = {
  compose: 'Compose',
  search: 'Search mail',
  ask: 'Ask about your mail',
  catchUp: 'Catch up on unread mail',
  cleanUp: 'Clean up mailing lists',
  goInbox: 'Go to Inbox',
  goStarred: 'Go to Starred',
  goSnoozed: 'Go to Snoozed',
  goSent: 'Go to Sent',
  goDrafts: 'Go to Drafts',
  goArchive: 'Go to Archive',
  goAllMail: 'Go to All Mail',
  goCalendar: 'Go to Calendar',
  goFiles: 'Go to Files',
  syncNow: 'Sync now',
  undo: 'Undo last action',
  toggleSidebar: 'Show or hide sidebar',
  cyclePane: 'Change reading pane',
  settings: 'Open Settings',
  help: 'Keyboard shortcuts',
};
for (const [action, title] of Object.entries(APP_COMMANDS)) {
  registerCommand({
    id: action,
    title,
    section: action.startsWith('go') ? 'Go to' : 'App',
    binding: `global:${action}`,
    when: () => true,
    run: () => runGlobalAction(action),
  });
}
for (const [kind, title] of [
  ['hour', 'Pause notifications for an hour'],
  ['tomorrow', 'Pause notifications until tomorrow morning'],
] as const) {
  registerCommand({
    id: `pause-${kind}`,
    title,
    section: 'App',
    when: () => true,
    run: () => pauseNotifications(pauseEnd(kind, Date.now())),
  });
}
registerCommand({
  id: 'pause-end',
  title: 'Resume notifications',
  section: 'App',
  when: () => useSettings.getState().settings.notificationsPausedUntil > Date.now(),
  run: () => pauseNotifications(0),
});
registerCommand({
  id: 'today',
  title: 'Today: your day, and who waits for you',
  section: 'App',
  when: () => true,
  run: () => {
    ui.getState().setUtility(null);
    useView.getState().closeReader();
  },
});
// With prepared mail the same key shows what is already known.
regs.get('catchUp')!.when = () => !showsForYou();
registerCommand({
  id: 'waiting',
  title: 'For you: what is ready and waits for your yes',
  section: 'App',
  binding: 'global:catchUp',
  when: showsForYou,
  run: () => ui.getState().setUtility('for_you'),
});
for (const [kind, title] of [
  ['spam', 'Go to Spam'],
  ['trash', 'Go to Trash'],
] as const) {
  registerCommand({
    id: `go-${kind}`,
    title,
    section: 'Go to',
    when: () => true,
    run: () => useView.getState().setView({ kind }),
  });
}
for (const theme of ['light', 'dark', 'system'] as const) {
  registerCommand({
    id: `theme-${theme}`,
    title: `Use ${theme} theme`,
    section: 'App',
    when: () => useSettings.getState().settings.theme !== theme,
    run: () => useSettings.getState().set({ theme }),
  });
}
registerCommand({
  id: 'quit',
  title: 'Quit Sift',
  section: 'App',
  when: () => true,
  run: () => void api.app_quit().catch(() => {}),
});
for (const tab of SETTINGS_TABS) {
  registerCommand({
    id: `settings-${tab}`,
    title: tab,
    section: 'Settings',
    when: () => true,
    run: () => useUi.getState().openSettings(tab),
  });
}
registerCommand({
  id: 'diag',
  title: 'Export diagnostics',
  section: 'App',
  when: () => true,
  run: () => void api.diagnostics_export(),
});
registerCommandProvider(() => {
  const all = places(useSettings.getState().settings.splitInbox, useTabs.getState().tabs);
  if (all.length < 2) return [];
  return all.map((p) => ({
    id: `tab-${p.id}`,
    title: p.label,
    section: 'Inbox',
    when: () => true,
    run: () => showPlace(p.id),
  }));
});
registerCommand({
  id: 'tab-from-search',
  title: 'Make an inbox tab from this search',
  section: 'Inbox',
  when: () => useView.getState().view.kind === 'search',
  run: tabFromSearch,
});
registerCommandProvider(() => {
  const { accounts } = useAccounts.getState();
  if (accounts.length < 2) return [];
  return accounts.map((a, i) => ({
    id: `account-${a.id}`,
    title: `Show only ${a.email}`,
    section: 'Accounts',
    binding: `global:account${i + 1}`,
    when: () => true,
    run: () => useView.getState().setScope(a.id),
  }));
});
registerCommandProvider(() =>
  Object.values(useLabels.getState().labels)
    .filter((l) => l.kind === 'user' && l.visible)
    .map((l) => ({
      id: `label-${l.account_id}-${l.id}`,
      title: l.name,
      section: 'Labels',
      when: () => true,
      run: () => {
        // A label belongs to one account; showing it means showing that account.
        useView.getState().setScope(l.account_id);
        useView.getState().setView({ kind: 'label', labelId: l.id });
      },
    })),
);
registerCommand({
  id: 'summarize',
  title: 'Summarize',
  section: 'Conversation',
  binding: 'thread:summarize',
  when: () => useView.getState().openThread != null && useAi.getState().status?.provider != null,
  run: () => void document.dispatchEvent(new CustomEvent(SUMMARIZE)),
});
registerCommand({
  id: 'about-sender',
  title: 'About the sender',
  section: 'Conversation',
  binding: 'thread:person',
  when: () => useView.getState().openThread != null,
  run: () => void document.dispatchEvent(new CustomEvent(ABOUT_SENDER)),
});
registerCommand({
  id: 'offer-times',
  title: 'Offer times',
  section: 'Conversation',
  when: () => hasCalendar(useCalendar.getState()),
  run: () => {
    // In an answer to the open conversation, or else in a new message.
    const thread = useView.getState().openThread;
    useUi
      .getState()
      .setCompose(thread ? { mode: 'reply', thread, offer: true } : { mode: 'new', offer: true });
  },
});
registerCommand({
  id: 'copy-code',
  title: 'Copy the newest code',
  section: 'App',
  binding: 'global:copyCode',
  when: () => newestCode() != null,
  run: () => runGlobalAction('copyCode'),
});
registerCommand({
  id: 'toggle-split',
  title: 'Split or unsplit the inbox',
  section: 'App',
  when: () => true,
  run: () => {
    const { settings, set } = useSettings.getState();
    return set({ splitInbox: !settings.splitInbox });
  },
});
