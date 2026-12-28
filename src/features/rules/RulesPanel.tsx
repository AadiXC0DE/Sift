import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { MoreHorizontal } from 'lucide-react';
import { api } from '../../app/ipc/commands';
import { on } from '../../app/ipc/events';
import type { Label } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { Menu } from '../../ui/Menu';
import { Switch } from '../../ui/Switch';
import { RuleFromWords } from '../ai/RuleFromWords';
import { useAi, useAiConnected } from '../ai/aiStore';
import type { MailRule } from '../mail-utilities/ipc';
import { EXAMPLES } from './examples';
import { ruleCalls, type RulesStatus } from './ipc';
import { RuleEditor } from './RuleEditor';
import { RuleLog } from './RuleLog';
import { RulesState, useRulesStatus } from './RulesState';
import { RunOnExisting } from './RunOnExisting';
import {
  describeThen,
  describeWhen,
  draftFrom,
  draftOf,
  emptyDraft,
  needsAi,
  storedInput,
  type Draft,
} from './sentence';
import { useRuleWish } from './wish';
import '../../styles/rules.css';

/**
 * Settings → Rules: when this, then that.
 *
 * What a rule can do is a closed list. Nothing in it sends, deletes for good,
 * forwards or opens anything, and the form has no field that could say so.
 */
export function RulesPanel({
  accountIds,
  accountNames,
}: {
  accountIds: string[];
  accountNames?: Record<string, string>;
}) {
  const [rules, setRules] = useState<Record<string, MailRule[]>>({});
  const [labels, setLabels] = useState<Record<string, Label[]>>({});
  const [did, setDid] = useState<Record<string, Record<string, number>>>({});
  const [errors, setErrors] = useState<Record<string, string | undefined>>({});
  const [editing, setEditing] = useState<Draft | null>(null);
  const [logOf, setLogOf] = useState<MailRule | null>(null);
  const [running, setRunning] = useState<MailRule | null>(null);
  const [status, setStatus] = useRulesStatus();
  const connected = useAiConnected();
  const wish = useRuleWish((s) => s.wish);

  const load = useCallback(async (accountId: string) => {
    const say = (e: unknown) => setErrors((all) => ({ ...all, [accountId]: readSiftError(e).message }));
    await Promise.all([
      ruleCalls.list(accountId).then((rows) => {
        setRules((all) => ({ ...all, [accountId]: rows }));
        setErrors((all) => ({ ...all, [accountId]: undefined }));
      }, say),
      api.labels_list(accountId).then((rows) => setLabels((all) => ({ ...all, [accountId]: rows })), say),
      ruleCalls.did(accountId).then(
        (counts) => setDid((all) => ({ ...all, [accountId]: counts })),
        // The list is complete without it.
        () => {},
      ),
    ]);
  }, []);
  // The accounts, not the array: a new one with the same ids is no news.
  const key = accountIds.join('|');
  useEffect(() => {
    const ids = key ? key.split('|') : [];
    const all = () => ids.forEach((id) => void load(id));
    all();
    let live = true;
    let off = () => {};
    on('rules:changed', all)
      .then((unlisten) => (live ? (off = unlisten) : unlisten()))
      .catch(() => {});
    return () => {
      live = false;
      off();
    };
  }, [key, load]);

  // Coming back from the form or the log, the focus is where it was opened.
  const add = useRef<HTMLButtonElement>(null);
  const back = useRef<string | null>(null);
  const shown = editing || logOf;
  useEffect(() => {
    if (shown || back.current === null) return;
    const row = [...document.querySelectorAll<HTMLElement>('.sift-rules [data-rule-id]')];
    const from = row.find((el) => el.dataset.ruleId === back.current)?.querySelector('button');
    (from ?? add.current)?.focus();
    back.current = null;
  }, [shown]);
  const open = (draft: Draft) => {
    back.current = draft.id ?? '';
    setEditing(draft);
  };
  const openLog = (rule: MailRule) => {
    back.current = rule.id;
    setLogOf(rule);
  };

  const accounts = useMemo(
    () => (key ? key.split('|') : []).map((id) => ({ id, name: accountNames?.[id] ?? id })),
    [key, accountNames],
  );
  const labelNames = useMemo(
    () => [
      ...new Set(
        Object.values(labels)
          .flat()
          .filter((l) => l.kind === 'user')
          .map((l) => l.name),
      ),
    ],
    [labels],
  );
  const all = accounts.flatMap((a) => rules[a.id] ?? []);
  const loaded = accounts.every((a) => rules[a.id] || errors[a.id]);

  if (!accounts.length) return <p>Add an account first. Rules belong to one.</p>;
  const first = accounts[0].id;

  if (editing)
    return (
      <RuleEditor
        key={editing.id ?? 'new'}
        initial={editing}
        accounts={accounts}
        labels={labels}
        onDone={(saved) => {
          setEditing(null);
          if (!saved) return;
          accounts.forEach((a) => void load(a.id));
          // “For you” has to know that something may be ready.
          void useAi.getState().load();
        }}
        onDelete={
          editing.id
            ? () => {
                const { accountId, id } = editing;
                back.current = '';
                setEditing(null);
                void ruleCalls
                  .delete(accountId, id!)
                  .catch((e) => setErrors((x) => ({ ...x, [accountId]: readSiftError(e).message })))
                  .then(() => load(accountId));
              }
            : undefined
        }
      />
    );
  if (logOf) return <RuleLog rule={logOf} onClose={() => setLogOf(null)} />;

  const change = async (accountId: string, work: Promise<unknown>) => {
    try {
      await work;
      await load(accountId);
    } catch (e) {
      await load(accountId);
      setErrors((x) => ({ ...x, [accountId]: readSiftError(e).message }));
    }
  };
  const turn = (rule: MailRule, enabled: boolean) => {
    // The switch answers at once. What is stored comes back with the list.
    setRules((x) => ({
      ...x,
      [rule.accountId]: x[rule.accountId].map((r) => (r.id === rule.id ? { ...r, enabled } : r)),
    }));
    void change(rule.accountId, ruleCalls.save({ ...storedInput(rule), enabled }, rule.revision));
  };
  const swap = (rows: MailRule[], at: number, by: 1 | -1) => {
    const ids = rows.map((r) => r.id);
    [ids[at], ids[at + by]] = [ids[at + by], ids[at]];
    void change(rows[at].accountId, ruleCalls.order(rows[at].accountId, ids));
  };
  return (
    <div className="sift-rules">
      <header>
        <p>
          A rule does something with mail as it arrives. It can’t send, forward or delete anything, and what
          it did can be undone.
        </p>
        <Button ref={add} onClick={() => open(emptyDraft(first))}>
          New rule
        </Button>
      </header>
      {connected && (
        <RuleFromWords
          key={wish ?? ''}
          labels={labelNames}
          wish={wish}
          onIdea={(idea) => {
            useRuleWish.setState({ wish: null });
            const own = (labels[first] ?? []).filter((l) => l.kind === 'user');
            open(draftFrom(first, idea, own));
          }}
        />
      )}
      {accounts.map((account) => {
        const rows = rules[account.id];
        const error = errors[account.id];
        if (!error && !rows?.length) return null;
        return (
          <section key={account.id} aria-label={`Rules of ${account.name}`}>
            {accounts.length > 1 && <h3>{account.name}</h3>}
            {error && (
              <p role="alert">
                {error}{' '}
                <button className="sift-link" onClick={() => void load(account.id)}>
                  Try again
                </button>
              </p>
            )}
            {!!rows?.length && (
              <ul>
                {rows.map((rule, i) => (
                  <Row
                    key={rule.id}
                    rule={rule}
                    did={did[account.id]?.[rule.id] ?? 0}
                    status={status}
                    labelName={(id) => labels[account.id]?.find((l) => l.id === id)?.name}
                    onEdit={() => open(draftOf(rule))}
                    onLog={() => openLog(rule)}
                    onTurn={(enabled) => turn(rule, enabled)}
                    menu={[
                      { label: 'Edit', action: () => open(draftOf(rule)) },
                      { label: 'What it did', action: () => openLog(rule) },
                      ...(rule.conditions.some((c) => c.field === 'about')
                        ? []
                        : [{ label: 'Run on mail that is here…', action: () => setRunning(rule) }]),
                      ...(i > 0 ? [{ label: 'Move up', action: () => swap(rows, i, -1) }] : []),
                      ...(i < rows.length - 1
                        ? [{ label: 'Move down', action: () => swap(rows, i, 1) }]
                        : []),
                    ]}
                  />
                ))}
              </ul>
            )}
          </section>
        );
      })}
      {all.length > 0 && status && all.some((r) => r.enabled && needsAi(r)) && (
        <RulesState status={status} onChange={setStatus} />
      )}
      {!loaded ? (
        <p role="status">Loading…</p>
      ) : (
        !all.length && (
          <section className="sift-rule-examples" aria-label="Start with one of these">
            <h3>Start with one of these</h3>
            <ul>
              {EXAMPLES.map((e) => (
                <li key={e.name}>
                  <button onClick={() => open(e.draft(first))}>
                    <b>{e.name}</b>
                    <span>{e.says}</span>
                  </button>
                </li>
              ))}
            </ul>
          </section>
        )
      )}
      {running && <RunOnExisting rule={running} onClose={() => setRunning(null)} />}
    </div>
  );
}

function Row({
  rule,
  did,
  status,
  labelName,
  menu,
  onEdit,
  onLog,
  onTurn,
}: {
  rule: MailRule;
  did: number;
  status: RulesStatus | null;
  labelName: (id: string) => string | undefined;
  menu: { label: string; action: () => void }[];
  onEdit: () => void;
  onLog: () => void;
  onTurn: (enabled: boolean) => void;
}) {
  const waits = useWaiting(rule, status);
  return (
    <li data-rule-id={rule.id}>
      <div>
        <button className="sift-rule-what" onClick={onEdit}>
          <b>{rule.name}</b>
          <span>
            {describeWhen(rule)}: {describeThen(rule.actions, labelName)}.
          </span>
        </button>
        {rule.lastError ? (
          <small role="alert">Turned off. {rule.lastError}</small>
        ) : waits ? (
          <small>{waits}</small>
        ) : did > 0 ? (
          <button className="sift-link" aria-label={`What ${rule.name} did`} onClick={onLog}>
            Did {did === 1 ? 'one thing' : `${did} things`} this week
          </button>
        ) : (
          rule.enabled && <small>Nothing yet this week</small>
        )}
      </div>
      <Menu
        trigger={
          <IconButton size="sm" tip={`More for ${rule.name}`}>
            <MoreHorizontal size={15} />
          </IconButton>
        }
        items={menu}
      />
      <Switch checked={rule.enabled} ariaLabel={`${rule.name} is on`} onChange={onTurn} />
    </li>
  );
}

/** Why a rule that needs an AI does nothing at the moment. */
function useWaiting(rule: MailRule, status: RulesStatus | null): string | null {
  const provider = useAi((s) => s.status?.provider ?? null);
  const excluded = useAi((s) => s.status?.excludedAccounts.includes(rule.accountId) ?? false);
  if (!rule.enabled || !needsAi(rule) || !status) return null;
  if (!provider || !status.agreed) return 'Waiting for an AI';
  if (excluded) return 'Waiting, because AI is turned off for this account';
  if (status.paused) return 'Paused, and catches up by itself';
  if (status.used >= status.limit) return 'Paused until tomorrow';
  return null;
}
