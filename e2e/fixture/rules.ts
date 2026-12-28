/** A stand-in for rules that understand: a few known answers about the demo mailbox, and a real log with undo. */
import type { ThreadDetail } from '../../src/app/ipc/types';
import type { AiStatus } from '../../src/features/ai/ipc';
import type { Ready } from '../../src/features/for-you/ipc';
import type { Did, LogEntry, RulesStatus, Tried } from '../../src/features/rules/ipc';
import { emit } from './bus';
import type { FixtureDb, FixtureRule, FixtureThread } from './dataset';

type Fit = [fit: Tried['fit'], reason: string];
/** What Claude says about the demo mailbox, by what the condition is about. */
const ABOUT: { words: RegExp; fits: Record<string, Fit> }[] = [
  {
    words: /invoice/i,
    fits: {
      'w-billing': ['yes', 'asks for the invoice for the booking screens'],
      'w-invoice': ['close', 'sends an invoice, doesn’t ask for one'],
      'w-costs': ['close', 'asks what one came to, is a colleague'],
    },
  },
  {
    words: /appointment|meeting/i,
    fits: {
      'w-kickoff': ['yes', 'moves the kick-off by a day'],
      'w-review': ['close', 'asks whether Thursday still suits'],
    },
  },
];
const REPLY =
  'Hi Julia,\n\nThanks for the reminder. The invoice for the booking screens goes out on Friday, with the order number on it.\n\nNora';

type Target = { accountId: string; threadId: string };
interface Stored extends LogEntry {
  before: string[];
}
interface Saved {
  log: Stored[];
  with: RulesStatus['with'];
  replies: Record<string, { rule: string; ruleId: string; text: string }>;
}

let paused: string | null = null;
let failing: string | null = null;
let used = 0;
let said: Tried[] = [];

export function rulesInbox(
  database: () => FixtureDb,
  passes: (rule: FixtureRule, t: FixtureThread) => boolean,
  relabel: (t: FixtureThread, labels: string[]) => void,
  ai: () => AiStatus,
  keepRules: () => void,
) {
  const saved: Saved = JSON.parse(
    localStorage.getItem('fixture:rules') ?? '{"log":[],"with":null,"replies":{}}',
  );
  const keep = () => localStorage.setItem('fixture:rules', JSON.stringify(saved));
  const key = (t: Target) => `${t.accountId}:${t.threadId}`;
  const status = (): RulesStatus => ({
    used,
    limit: 500,
    paused,
    with: saved.with,
    agreed: ai().provider != null && ai().provider === saved.with,
  });
  const aboutOf = (rule: FixtureRule) => rule.conditions.find((c) => c.field === 'about')?.value;
  const exact = (rule: FixtureRule): FixtureRule => ({
    ...rule,
    conditions: rule.conditions.filter((c) => c.field !== 'about'),
  });
  const passesExact = (rule: FixtureRule, t: FixtureThread) =>
    !exact(rule).conditions.length || passes(exact(rule), t);
  const judge = (words: string, t: FixtureThread): Fit => {
    // Another way to put it: bills count as well.
    if (/or sends one/.test(words) && t.id === 'w-invoice') return ['yes', '€1,840 due on Friday'];
    const known = ABOUT.find((a) => a.words.test(words))?.fits[t.id];
    return (
      known ?? (/could I have an invoice/i.test(t.subject) ? ['yes', 'asks for an invoice'] : ['no', ''])
    );
  };
  const show = (t: Target) => {
    emit('store:threads', { account_id: t.accountId, thread_ids: [t.threadId] });
    emit('rules:changed', null);
  };
  const act = (rule: FixtureRule, t: FixtureThread, reason: string) => {
    const before = [...t.labelIds];
    const labels = new Set(before);
    const did = rule.actions.flatMap((a): Did[] => {
      const kind = a.kind as Did['kind'];
      if (kind === 'addLabel') {
        if (labels.has(a.labelId!)) return [];
        labels.add(a.labelId!);
        return [{ kind, label: database().labels.find((l) => l.id === a.labelId)?.name }];
      }
      if (kind === 'star') labels.add('STARRED');
      if (kind === 'markRead') labels.delete('UNREAD');
      if (kind === 'archive' && !labels.delete('INBOX'))
        return [{ kind, not: 'it had left the inbox already' }];
      if (kind === 'draftReply') {
        saved.replies[`${t.accountId}:${t.id}`] = { rule: rule.name, ruleId: rule.id, text: REPLY };
      }
      return [{ kind }];
    });
    relabel(t, [...labels]);
    saved.log.unshift({
      id: Math.max(0, ...saved.log.map((e) => e.id)) + 1,
      ruleId: rule.id,
      rule: rule.name,
      accountId: t.accountId,
      threadId: t.id,
      from: t.participants[0]?.n ?? t.participants[0]?.e ?? '',
      subject: t.subject,
      at: Date.now(),
      did,
      reason,
      undone: false,
      stays: did.every((d) => d.kind === 'notify') ? '' : null,
      before,
    });
    keep();
    show({ accountId: t.accountId, threadId: t.id });
  };
  const why = (rule: FixtureRule, t: FixtureThread) => {
    const c = rule.conditions.find((x) => passes({ ...rule, conditions: [x] }, t)) ?? rule.conditions[0];
    return c.field === 'subject' ? `“${c.value}” in the subject` : `from ${c.value}`;
  };
  const work = (t: FixtureThread) => {
    const rules = database().rules.filter((r) => r.enabled && r.accountId === t.accountId);
    for (const rule of rules) {
      const words = aboutOf(rule);
      if (!passesExact(rule, t)) continue;
      if (words === undefined) act(rule, t, why(rule, t));
      else if (status().agreed) {
        if (failing) paused = failing;
        else {
          used += 1;
          const [fit, reason] = judge(words, t);
          if (fit === 'yes') act(rule, t, reason);
        }
        emit('rules:changed', null);
      }
    }
  };
  const thread = (t: Target) =>
    database().threads.find((x) => x.accountId === t.accountId && x.id === t.threadId);
  const needsAi = (r: FixtureRule) =>
    aboutOf(r) !== undefined || r.actions.some((a) => a.kind === 'draftReply');
  return {
    detail: (t: FixtureThread): Pick<ThreadDetail, 'rules' | 'ruleReplies'> => {
      const rules = saved.log.filter((e) => e.threadId === t.id && e.accountId === t.accountId && !e.undone);
      const reply = saved.replies[`${t.accountId}:${t.id}`];
      return {
        ...(rules.length ? { rules } : {}),
        ...(reply ? { ruleReplies: [{ label: reply.rule, text: reply.text }] } : {}),
      };
    },
    /** What For you has besides. */
    forYou: (items: Ready[], toRow: (t: FixtureThread) => Ready['row']): Ready[] => {
      const own = Object.entries(saved.replies).flatMap(([at, reply]): Ready[] => {
        const [accountId, threadId] = at.split(':');
        const t = thread({ accountId, threadId });
        if (!t) return [];
        const there = items.find((i) => i.row.id === threadId);
        const replies = [{ label: reply.rule, text: reply.text }, ...(there?.replies ?? [])];
        return [{ row: there?.row ?? toRow(t), kind: 'answer', replies, byRules: 1 }];
      });
      return [...items.filter((i) => !own.some((o) => o.row.id === i.row.id)), ...own];
    },
    done: (targets: Target[]) => {
      for (const t of targets) delete saved.replies[key(t)];
      keep();
    },
    rulesWith: () => saved.with,
    /** New mail came in. */
    arrived: (t: FixtureThread) => window.setTimeout(() => work(t), 250),
    /** A rule was saved: by turning it on in the form the user agrees. */
    saved: (args: Record<string, unknown>) => {
      if (args.agree) saved.with = ai().provider;
      if (!database().rules.some(needsAi)) saved.with = null;
      keep();
    },
    commands: {
      rules_order: (args: Record<string, unknown>) => {
        const ids = args.ruleIds as string[];
        const own = database().rules.filter((r) => r.accountId === args.accountId);
        own.forEach((r) => (r.sortOrder = ids.indexOf(r.id)));
        keepRules();
        return own.sort((a, b) => a.sortOrder - b.sortOrder);
      },
      rules_did: (args: Record<string, unknown>) => {
        const counts: Record<string, number> = {};
        for (const e of saved.log) {
          if (e.accountId === args.accountId && !e.undone) counts[e.ruleId] = (counts[e.ruleId] ?? 0) + 1;
        }
        return counts;
      },
      rules_log: (args: Record<string, unknown>) => saved.log.filter((e) => e.ruleId === args.ruleId),
      rules_undo: (args: Record<string, unknown>) => {
        const stays = new Set<string>();
        let undone = 0;
        for (const e of saved.log.filter((x) => (args.ids as number[]).includes(x.id))) {
          if (e.stays !== null || e.undone) {
            if (e.stays) stays.add(e.stays);
            continue;
          }
          const t = thread(e);
          if (t) relabel(t, e.before);
          delete saved.replies[key(e)];
          e.undone = true;
          undone += 1;
          show(e);
        }
        keep();
        return { undone, stays: [...stays] };
      },
      rules_status: status,
      rules_agree: () => {
        saved.with = ai().provider;
        keep();
        return status();
      },
      rules_retry: () => {
        paused = null;
        return status();
      },
      rules_try: async (args: Record<string, unknown>) => {
        const rule = args.rule as FixtureRule;
        said = args.said as Tried[];
        await new Promise((r) => setTimeout(r, 150));
        if (failing) throw { code: 'ai_failed', message: failing, retryable: true };
        const words = aboutOf(rule);
        const recent = database()
          .threads.filter((t) => t.accountId === rule.accountId)
          .filter((t) => !t.labelIds.some((l) => ['SPAM', 'TRASH', 'DRAFT'].includes(l)))
          .filter((t) => t.participants[0]?.e !== 'nora@harborstudio.example')
          .sort((a, b) => b.lastMessageAt - a.lastMessageAt);
        const passing =
          words === undefined ? recent : recent.filter((t) => passesExact(rule, t)).slice(0, 40);
        const tried = passing.map((t): Tried => {
          const known = said.find((s) => s.threadId === t.id);
          if (known) return known;
          if (words !== undefined) used += 1;
          const [fit, reason] =
            words !== undefined
              ? judge(words, t)
              : passesExact(rule, t)
                ? ['yes' as const, why(rule, t)]
                : ['no' as const, ''];
          return {
            threadId: t.id,
            messageId: `${t.id}-m`,
            from: t.participants[0]?.n ?? t.participants[0]?.e ?? '',
            subject: t.subject,
            at: t.lastMessageAt,
            fit,
            reason,
            byUser: false,
          };
        });
        const shown = words === undefined ? tried.filter((t) => t.fit === 'yes') : tried;
        return { looked: tried.length, fits: tried.filter((t) => t.fit === 'yes').length, tried: shown };
      },
    },
    control: {
      /** From now on nothing can be asked, for this reason; `null` ends that. */
      fail: (message: string | null) => {
        failing = message;
      },
      /** Let the rules look at mail that is there, as if it had just come. */
      sift: (ids: string[]) =>
        database()
          .threads.filter((t) => ids.includes(t.id))
          .forEach(work),
      /** What the user had said when a rule was tried last. */
      said: () => said.filter((t) => t.byUser).map((t) => ({ id: t.threadId, fits: t.fit === 'yes' })),
      /** Time went by: the log entry about this conversation can't be undone. */
      stays: (threadId: string, reason: string) => {
        for (const e of saved.log) if (e.threadId === threadId) e.stays = reason;
        keep();
        emit('rules:changed', null);
      },
    },
  };
}
