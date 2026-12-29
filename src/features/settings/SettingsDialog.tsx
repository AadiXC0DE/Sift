import React from 'react';
import { Dialog } from '../../ui/Dialog';
import { Segmented } from '../../ui/Segmented';
import { Switch } from '../../ui/Switch';
import { useKeymapStore } from '../../keymap/keymapStore';
import { useTabs } from '../tabs/tabsStore';
import { useSnippets } from '../snippets/snippetsStore';
import { useSettings } from '../../stores/settingsStore';
import { useAccounts } from '../../stores/accountsStore';
import { forgetAccount } from './forgetAccount';
import { api } from '../../app/ipc/commands';
import { Button } from '../../ui/Button';
import { formatShortcut } from '../../keymap/format';
import { ShortcutList } from '../../keymap/ShortcutList';
import { platformWords } from '../../lib/platform';
import { LogosRow } from '../faces/LogosRow';
import { AccountAddresses } from '../addresses/AccountAddresses';
import { SCALES } from '../../lib/scale';
import { useUi, type SettingsTab } from '../../stores/uiStore';
import { AiSettings } from '../ai/AiSettings';
import { CalendarSettings } from '../calendar/CalendarSettings';
import { SettingsNav } from './SettingsNav';
import { showSetting } from './showSetting';
import { StoragePanel } from './StoragePanel';
import { UpdatesPanel } from '../updates/UpdatesPanel';
import { NotificationSettings } from '../notifications/NotificationSettings';
import { VipPanel } from '../notifications/VipPanel';
import { ActionsPanel } from '../own-actions/ActionsPanel';
import { InboxPanel } from '../tabs/InboxPanel';
import { FontRow } from '../themes/FontRow';
import { ThemePicker } from '../themes/ThemePicker';
import { SnippetsPanel } from '../snippets/SnippetsPanel';
import { RulesPanel } from '../rules/RulesPanel';
import { toast } from 'sonner';
import { readSiftError } from '../../lib/siftError';
import '../../styles/settings.css';
import type { Account, BackgroundState, Settings } from '../../app/ipc/types';

const accents = ['blue', 'indigo', 'violet', 'rose', 'orange', 'green', 'teal', 'graphite'] as const;

/** Everything the user set up, in one file for another computer or a friend. */
function SetupRow() {
  const say = (e: unknown) => void toast.error(readSiftError(e).message);
  const bring = async () => {
    if (!(await api.setup_import())) return;
    await Promise.all([
      useSettings.getState().load(),
      useKeymapStore.getState().load(),
      useTabs.getState().load(),
      useSnippets.getState().load(true),
      useAccounts.getState().refresh(),
    ]);
    toast.success('Your setup is in place');
  };
  return (
    <Row
      label="Your setup"
      hint="Settings, themes, tabs, rules, actions, shortcuts, snippets, and your addresses with their signatures, in one file. No mail or passwords."
    >
      <div style={{ display: 'flex', gap: 8 }}>
        <Button
          size="sm"
          onClick={() => void api.setup_export().then((done) => void (done && toast.success('Saved')), say)}
        >
          Export
        </Button>
        <Button size="sm" onClick={() => void bring().catch(say)}>
          Import
        </Button>
      </div>
    </Row>
  );
}

/** What happens without the window. Rust and the system own both answers. */
function BackgroundRows() {
  const [state, setState] = React.useState<BackgroundState | null>(null);
  React.useEffect(() => {
    api.background_get().then(setState, () => {});
  }, []);
  if (!state) return null;
  const change = (next: BackgroundState) => {
    setState(next);
    api.background_set(next).then(setState, (e) => {
      setState(state);
      toast.error(readSiftError(e).message);
    });
  };
  return (
    <>
      <Row
        label="Keep running when the window is closed"
        hint="Scheduled mail leaves, reminders come and new mail is announced."
      >
        <Switch
          checked={state.keepRunning}
          ariaLabel="Keep running when the window is closed"
          onChange={(keepRunning) => change({ keepRunning, startAtLogin: keepRunning && state.startAtLogin })}
        />
      </Row>
      {state.keepRunning && (
        <Row label="Start with the computer" hint="In the background, without opening the window.">
          <Switch
            checked={state.startAtLogin}
            ariaLabel="Start with the computer"
            onChange={(startAtLogin) => change({ ...state, startAtLogin })}
          />
        </Row>
      )}
    </>
  );
}

/** The accent a theme brings, in the mode that is on. */
function themeAccent({ colorTheme }: Settings): string | undefined {
  const dark = document.documentElement.dataset.theme === 'dark';
  return (colorTheme?.[dark ? 'dark' : 'light'] ?? colorTheme?.light ?? colorTheme?.dark)?.accent;
}

function AccountSettingsRow({ account }: { account: Account }) {
  const refresh = useAccounts((state) => state.refresh);
  const [editingPassword, setEditingPassword] = React.useState(false);
  const [password, setPassword] = React.useState('');
  const [saving, setSaving] = React.useState(false);

  const [removing, setRemoving] = React.useState<{ message: string } | null>(null);

  // Drafts and queued mail exist only on this device, so removal names them.
  const askRemove = async () => {
    const counts = await api.accounts_removal_preview(account.id).catch(() => null);
    const lost = counts
      ? [
          counts.drafts ? `${counts.drafts} local draft${counts.drafts === 1 ? '' : 's'}` : '',
          counts.queued ? `${counts.queued} unsynced change${counts.queued === 1 ? '' : 's'}` : '',
        ].filter(Boolean)
      : [];
    setRemoving({
      message: lost.length
        ? `This deletes the downloaded mail and ${lost.join(' and ')}.`
        : 'This deletes the downloaded mail from this device.',
    });
  };
  const remove = async () => {
    setSaving(true);
    try {
      await api.accounts_remove(account.id);
      await forgetAccount(account.id);
      await refresh();
    } catch (e) {
      toast.error(readSiftError(e).message);
      setSaving(false);
      setRemoving(null);
    }
  };

  const reconnectAppPassword = async () => {
    setSaving(true);
    try {
      await api.accounts_update_app_password(account.id, password);
      setPassword('');
      setEditingPassword(false);
      await refresh();
      toast.success('Account reconnected');
    } catch {
      toast.error('That app password did not work');
    } finally {
      setSaving(false);
    }
  };

  const reconnectGoogle = async () => {
    setSaving(true);
    try {
      await api.accounts_add_google(account.email);
      await refresh();
      toast.success('Account reconnected');
    } catch {
      toast.error('Could not reconnect this Google account');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div
      style={{
        display: 'flex',
        gap: 8,
        alignItems: 'center',
        border: '1px solid var(--border)',
        borderRadius: 8,
        padding: '10px 12px',
        background: 'var(--n1)',
        flexWrap: 'wrap',
      }}
    >
      <span
        style={{
          flex: 1,
          fontSize: 13,
          minWidth: 160,
          overflow: 'hidden',
          textOverflow: 'ellipsis',
        }}
      >
        {account.email}
        {account.sync_state === 'reauth' && (
          <span style={{ color: 'var(--danger)', marginLeft: 8 }}>Reconnect required</span>
        )}
      </span>
      <select
        aria-label="Account color"
        value={account.color}
        onChange={(event) => void api.accounts_update({ id: account.id, color: event.target.value })}
        className="sift-select"
      >
        {accents.map((color) => (
          <option key={color} value={color}>
            {color[0].toUpperCase() + color.slice(1)}
          </option>
        ))}
      </select>
      {account.auth_kind === 'app_password' ? (
        <Button size="sm" variant="ghost" onClick={() => setEditingPassword((value) => !value)}>
          Reconnect
        </Button>
      ) : (
        <Button size="sm" variant="ghost" disabled={saving} onClick={() => void reconnectGoogle()}>
          Reconnect
        </Button>
      )}
      <Button size="sm" variant="ghost" onClick={() => void askRemove()}>
        Remove
      </Button>
      {removing && (
        <div role="alertdialog" aria-label={`Remove ${account.email}`} className="sift-confirm">
          <span>{removing.message} Mail in Gmail is not touched.</span>
          <Button size="sm" onClick={() => setRemoving(null)}>
            Keep account
          </Button>
          <Button size="sm" variant="danger" disabled={saving} onClick={() => void remove()}>
            Remove from Sift
          </Button>
        </div>
      )}
      {editingPassword && (
        <div style={{ width: '100%', display: 'flex', gap: 8 }}>
          <input
            type="password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
            placeholder="16-character Google app password"
            aria-label={`App password for ${account.email}`}
            autoComplete="off"
            style={{
              flex: 1,
              height: 30,
              border: '1px solid var(--border-strong)',
              borderRadius: 6,
              padding: '0 10px',
              background: 'var(--bg-raised)',
              color: 'var(--fg)',
            }}
          />
          <Button
            size="sm"
            disabled={saving || password.trim().length < 16}
            onClick={() => void reconnectAppPassword()}
          >
            {saving ? 'Checking…' : 'Save'}
          </Button>
        </div>
      )}
      <AccountAddresses account={account} />
    </div>
  );
}

export function SettingsDialog({
  open,
  onClose,
  onAddAccount,
}: {
  open: boolean;
  onClose: () => void;
  onAddAccount?: () => void;
}) {
  const settings = useSettings((s) => s.settings);
  const set = useSettings((s) => s.set);
  const accounts = useAccounts((s) => s.accounts);
  const refreshAccounts = useAccounts((s) => s.refresh);
  const tab = useUi((s) => s.settingsTab);
  const setTab = useUi((s) => s.setSettingsTab);
  const page = React.useRef<HTMLDivElement>(null);
  /** A setting that was searched for: shown once on its page. */
  const [find, setFind] = React.useState<{ tab: SettingsTab; at: string } | null>(null);
  React.useEffect(() => {
    if (open && find && page.current) return showSetting(page.current, find.at);
  }, [open, find]);
  // Per-account panels name the account by its address, never by an opaque id.
  const accountIds = accounts.map((a) => a.id);
  const accountNames = Object.fromEntries(accounts.map((a) => [a.id, a.email]));

  React.useEffect(() => {
    if (open) void refreshAccounts();
    else setFind(null);
  }, [open, refreshAccounts]);

  return (
    <Dialog open={open} onClose={onClose} title="Settings" width={940}>
      <div className="sift-settings">
        <SettingsNav
          tab={tab}
          onTab={(t) => {
            setFind(null);
            setTab(t);
          }}
          onFind={(t, at) => {
            setTab(t);
            setFind({ tab: t, at });
          }}
        />
        {/* A new page starts at its top. */}
        <div key={tab} ref={page} role="region" aria-label={tab}>
          <h2>{tab}</h2>
          {tab === 'General' && (
            <>
              <Row label="Reading pane">
                <Segmented
                  value={settings.readingPane as never}
                  onChange={(v) => void set({ readingPane: v })}
                  options={[
                    { value: 'right', label: 'Right' },
                    { value: 'bottom', label: 'Bottom' },
                    { value: 'off', label: 'Off' },
                  ]}
                />
              </Row>
              <Row label="After archive, go to">
                <Segmented
                  value={settings.afterArchive as never}
                  onChange={(v) => void set({ afterArchive: v })}
                  options={[
                    { value: 'next', label: 'Next' },
                    { value: 'prev', label: 'Previous' },
                    { value: 'list', label: 'Back to list' },
                  ]}
                />
              </Row>
              <Row label="Undo send delay">
                <Segmented
                  value={String(settings.undoSendDelay) as never}
                  onChange={(v) => void set({ undoSendDelay: Number(v) })}
                  options={['0', '5', '10', '20', '30'].map((x) => ({ value: x, label: `${x}s` }))}
                />
              </Row>
              <Row label="Mark as read">
                <Segmented
                  value={settings.markAsRead as never}
                  onChange={(v) => void set({ markAsRead: v })}
                  options={[
                    { value: 'on-open', label: 'On open' },
                    { value: 'after-2s', label: 'After 2s' },
                    { value: 'manual', label: 'Manually' },
                  ]}
                />
              </Row>
              <Row label="Send and archive as default">
                <Switch
                  checked={settings.sendAndArchiveDefault}
                  onChange={(v) => void set({ sendAndArchiveDefault: v })}
                />
              </Row>
              {/*
                The snooze timer lives on this device (P6.5), so the policy that
                decides whether a woken conversation returns unread belongs next
                to the other delivery choices rather than nowhere at all.
              */}
              <Row label="Wake snoozed conversations unread">
                <Switch
                  checked={settings.wakeSnoozedUnread}
                  ariaLabel="Wake snoozed conversations unread"
                  onChange={(v) => void set({ wakeSnoozedUnread: v })}
                />
              </Row>
              <Row
                label="Show codes, parcels, trips and bills"
                hint="Read from your mail on this computer, without AI. Turned off, Sift forgets them."
              >
                <Switch
                  checked={settings.atHand}
                  ariaLabel="Show codes, parcels, trips and bills"
                  onChange={(v) => void set({ atHand: v })}
                />
              </Row>
              <BackgroundRows />
              <Button
                onClick={() => {
                  toast.promise(api.sync_now(), {
                    loading: 'Syncing…',
                    success: 'Sync started',
                    error: 'Sync failed',
                  });
                }}
                style={{ alignSelf: 'flex-start' }}
              >
                Sync now
              </Button>
            </>
          )}
          {tab === 'Appearance' && (
            <>
              <Row label="Mode">
                <Segmented
                  value={settings.theme as never}
                  onChange={(v) => void set({ theme: v })}
                  options={[
                    { value: 'system', label: 'System' },
                    { value: 'light', label: 'Light' },
                    { value: 'dark', label: 'Dark' },
                  ]}
                />
              </Row>
              <ThemePicker />
              <Row label="Accent">
                <div style={{ display: 'flex', gap: 8 }}>
                  {settings.colorTheme && (
                    <button
                      onClick={() => void set({ accent: 'theme' })}
                      title="From the theme"
                      aria-label="From the theme"
                      aria-pressed={settings.accent === 'theme'}
                      className="sift-swatch"
                      style={{ background: themeAccent(settings) }}
                    />
                  )}
                  {accents.map((a) => (
                    <button
                      key={a}
                      onClick={() => void set({ accent: a })}
                      title={a[0].toUpperCase() + a.slice(1)}
                      aria-pressed={settings.accent === a}
                      className="sift-swatch"
                      style={{ background: `var(--swatch-${a})` }}
                      data-accent-swatch={a}
                    />
                  ))}
                </div>
              </Row>
              <FontRow />
              <Row label="Density">
                <Segmented
                  value={settings.density as never}
                  onChange={(v) => void set({ density: v })}
                  options={[
                    { value: 'compact', label: 'Compact' },
                    { value: 'default', label: 'Default' },
                    { value: 'comfortable', label: 'Comfortable' },
                  ]}
                />
              </Row>
              <Row label="Preview in the list">
                <Segmented
                  value={String(settings.snippetLines) as never}
                  onChange={(v) => void set({ snippetLines: Number(v) })}
                  options={[
                    { value: '0', label: 'Off' },
                    { value: '1', label: 'Beside the subject' },
                    { value: '2', label: 'Own line' },
                  ]}
                />
              </Row>
              <Row label="Group by day" hint="Today, Yesterday and so on, above the mail of each.">
                <Switch checked={settings.groupByDay} onChange={(v) => void set({ groupByDay: v })} />
              </Row>
              <Row
                label="Size of everything"
                hint={`Also with ${formatShortcut('⌘=')} and ${formatShortcut('⌘-')}.`}
              >
                <Segmented
                  value={String(settings.interfaceScale) as never}
                  onChange={(v) => void set({ interfaceScale: Number(v) })}
                  options={SCALES.map((n) => ({ value: String(n), label: `${n}%` }))}
                />
              </Row>
              <Row label="Text of messages" hint="Newsletters keep the size their sender chose.">
                <Segmented
                  value={String(settings.messageFontSize) as never}
                  onChange={(v) => void set({ messageFontSize: Number(v) })}
                  options={[
                    { value: '13', label: 'Small' },
                    { value: '14', label: 'Default' },
                    { value: '16', label: 'Large' },
                    { value: '18', label: 'Larger' },
                  ]}
                />
              </Row>
              <Row label="Avatars in list">
                <Switch checked={settings.avatarsInList} onChange={(v) => void set({ avatarsInList: v })} />
              </Row>
              <LogosRow />
              <Row label="Dark mode for messages">
                <Segmented
                  value={settings.darkModeEmails as never}
                  onChange={(v) => void set({ darkModeEmails: v })}
                  options={[
                    { value: 'auto', label: 'Auto' },
                    { value: 'always', label: 'Always' },
                    { value: 'never', label: 'Never' },
                  ]}
                />
              </Row>
            </>
          )}
          {tab === 'Inbox' && <InboxPanel accountIds={accountIds} />}
          {tab === 'Accounts' && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              {accounts.map((account) => (
                <AccountSettingsRow key={account.id} account={account} />
              ))}
              <Button
                onClick={() => (onAddAccount ? onAddAccount() : undefined)}
                style={{ alignSelf: 'flex-start' }}
              >
                Add account
              </Button>
            </div>
          )}
          {tab === 'AI' && <AiSettings />}
          {tab === 'Calendar' && <CalendarSettings />}
          {tab === 'Shortcuts' && <ShortcutList editable />}
          {/*
            Notifications are delivered by the native runtime (P8.4): this
            panel writes the delivery policy the backend enforces, and the
            frontend never posts a notification of its own. The legacy
            `settings.notifications` value is not read here — two sources of
            truth are what made the setting and the behavior disagree.
          */}
          {tab === 'Notifications' && (
            <>
              <NotificationSettings accountIds={accountIds} accountNames={accountNames} />
              <Row label={platformWords().badge}>
                <Segmented
                  value={settings.dockBadge as never}
                  onChange={(v) => void set({ dockBadge: v })}
                  options={[
                    { value: 'unread', label: 'Unread in Inbox' },
                    { value: 'off', label: 'Off' },
                  ]}
                />
              </Row>
            </>
          )}
          {tab === 'VIPs' && <VipPanel accountIds={accountIds} accountNames={accountNames} />}
          {tab === 'Rules' && <RulesPanel accountIds={accountIds} accountNames={accountNames} />}
          {tab === 'Actions' && <ActionsPanel />}
          {tab === 'Snippets' && <SnippetsPanel />}
          {tab === 'Privacy' && (
            <>
              <Row
                label="Remote images"
                hint="Images hosted by the sender can tell them you opened the message."
              >
                <Segmented
                  value={settings.remoteContentMode as 'ask' | 'allow' | 'block'}
                  onChange={(v) => void set({ remoteContentMode: v, remoteContentChoicePending: false })}
                  options={[
                    { value: 'ask', label: 'Ask' },
                    { value: 'allow', label: 'Always load' },
                    { value: 'block', label: 'Never load' },
                  ]}
                />
              </Row>
              <Row
                label="Remove tracking pixels"
                hint="Invisible images that report opens. Applies even when images load."
              >
                <Switch checked={settings.stripTrackers} onChange={(v) => void set({ stripTrackers: v })} />
              </Row>
            </>
          )}
          {tab === 'Storage' && <StoragePanel />}
          {tab === 'Updates' && <UpdatesPanel />}
          {tab === 'Advanced' && (
            <>
              <Row label="Keep mail offline" hint="Older messages download when you open them.">
                <Segmented
                  value={settings.offlineBodyCache as never}
                  onChange={(v) => void set({ offlineBodyCache: v })}
                  options={[
                    { value: '6m', label: '6 months' },
                    { value: '2y', label: '2 years' },
                    { value: 'all', label: 'Everything' },
                  ]}
                />
              </Row>
              <Row label="Space for attachments" hint="The ones you haven’t opened for longest go first.">
                <Segmented
                  value={settings.attachmentCacheSize as never}
                  onChange={(v) => void set({ attachmentCacheSize: v })}
                  options={[
                    { value: '512MB', label: '512 MB' },
                    { value: '1GB', label: '1 GB' },
                    { value: '2GB', label: '2 GB' },
                    { value: '5GB', label: '5 GB' },
                  ]}
                />
              </Row>
              <SetupRow />
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8, alignItems: 'flex-start' }}>
                <Button onClick={() => void api.diagnostics_export()}>Export diagnostics</Button>
                <Button
                  onClick={() => {
                    localStorage.clear();
                    window.location.reload();
                  }}
                >
                  Reset window layout
                </Button>
              </div>
            </>
          )}
        </div>
      </div>
    </Dialog>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="sift-setting">
      <span>
        {label}
        {hint && <small>{hint}</small>}
      </span>
      {children}
    </div>
  );
}
