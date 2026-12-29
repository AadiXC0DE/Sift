import { call } from '../../app/ipc/commands';
import type { AiProvider } from '../ai/ipc';
import type { MailRule, MailRuleInput, RuleActionKind } from '../mail-utilities/ipc';

/** One thing a rule did to a message, or `not` and why. */
export interface Did {
  kind: RuleActionKind;
  /** The name the label had. */
  label?: string;
  /** When a snooze ends or a reminder comes. */
  until?: number;
  not?: string;
}

/** What a rule did to one message. Mirrors `rules::log::Entry`. */
export interface LogEntry {
  id: number;
  ruleId: string;
  /** The name of the rule. */
  rule: string;
  accountId: string;
  threadId: string;
  from: string;
  subject: string;
  at: number;
  did: Did[];
  reason: string;
  undone: boolean;
  /** Why it can't be undone. Empty when there is nothing to undo. */
  stays: string | null;
}

/** A conversation a rule was tried on. `close`: just missed. */
export interface Tried {
  threadId: string;
  messageId: string;
  from: string;
  subject: string;
  at: number;
  fit: 'yes' | 'close' | 'no';
  reason: string;
  /** The user said so, and not the rule. */
  byUser: boolean;
}

export interface Trial {
  /** How many conversations it was tried on, and how many it fits. */
  looked: number;
  fits: number;
  tried: Tried[];
}

/** Whether the rules that need an AI can go on. */
export interface RulesStatus {
  /** Messages looked at today, and the most there can be. */
  used: number;
  limit: number;
  /** Why nothing is looked at at the moment. */
  paused: string | null;
  /** Whose AI the user agreed to, and whether that is the one connected. */
  with: AiProvider | null;
  agreed: boolean;
}

/** Mirrors `src-tauri/src/commands/rules.rs`. */
export const ruleCalls = {
  list: (accountId: string) => call<MailRule[]>('rules_list', { accountId }),
  /** `agree`: the form said what the AI gets, and the user turned the rule on. */
  save: (rule: MailRuleInput, expectedRevision?: number, tried: Tried[] = [], agree = false) =>
    call<MailRule>('rules_upsert', { rule, expectedRevision, tried, agree }),
  delete: (accountId: string, ruleId: string) => call<void>('rules_delete', { accountId, ruleId }),
  order: (accountId: string, ruleIds: string[]) => call<MailRule[]>('rules_order', { accountId, ruleIds }),
  /** `ai.cancel(id)` stops it. */
  try: (id: string, rule: MailRuleInput, said: Tried[]) => call<Trial>('rules_try', { id, rule, said }),
  /** How many things each rule did this week, by its id. */
  did: (accountId: string) => call<Record<string, number>>('rules_did', { accountId }),
  log: (accountId: string, ruleId: string) => call<LogEntry[]>('rules_log', { accountId, ruleId }),
  undo: (ids: number[]) => call<{ undone: number; stays: string[] }>('rules_undo', { ids }),
  status: () => call<RulesStatus>('rules_status'),
  /** Let the AI that is connected now decide. */
  agree: () => call<RulesStatus>('rules_agree'),
  retry: () => call<RulesStatus>('rules_retry'),
};
