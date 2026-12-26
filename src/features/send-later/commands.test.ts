/**
 * What the app sends for Send Later against what the Rust commands take.
 *
 * The browser tests run on a fixture that accepts whatever the app sends, so
 * they cannot see a wrong argument: "Edit time" failed in every real build.
 */
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { beforeEach, expect, it, vi } from 'vitest';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke, Channel: class {} }));

import { api } from '../../app/ipc/commands';
import { utilities } from '../mail-utilities/ipc';
import { scheduleRequest } from './ScheduleDialog';

const rust = (file: string) => readFileSync(path.resolve(process.cwd(), 'src-tauri/src', file), 'utf8');
const COMMANDS = rust('commands/compose.rs');
const camel = (name: string) => name.replace(/_(\w)/g, (_, c: string) => c.toUpperCase());

/** `argument -> optional` for one command, without what Tauri hands over. */
function parameters(command: string): Map<string, boolean> {
  const found = new RegExp(`pub async fn ${command}\\(([\\s\\S]*?)\\)\\s*->`).exec(COMMANDS);
  if (!found) throw new Error(`no command ${command}`);
  const all = [...found[1].matchAll(/(\w+):\s*((?:[^,<]|<[^>]*>)+)/g)];
  return new Map(
    all
      .filter(([, , type]) => !/State<|AppHandle/.test(type))
      .map(([, name, type]) => [camel(name), type.trim().startsWith('Option<')]),
  );
}

beforeEach(() => {
  invoke.mockReset().mockResolvedValue({ opId: 1, notBefore: 0 });
});

const choice = {
  notBefore: 1_900_000_000_000,
  localTime: '2030-03-17T17:46',
  timezone: 'UTC',
  archiveAfterSend: true,
};

it.each<[string, () => Promise<unknown>]>([
  ['drafts_send', () => api.drafts_send({ localId: 'd', revision: 1, notBefore: 5, archiveAfterSend: true })],
  ['drafts_send', () => api.drafts_send({ localId: 'd', revision: 1, schedule: scheduleRequest(choice) })],
  ['drafts_resume', () => api.drafts_resume({ localId: 'd' })],
  ['drafts_unschedule', () => api.drafts_unschedule({ localId: 'd' })],
  ['send_reschedule', () => utilities.send_reschedule({ opId: 1, request: scheduleRequest(choice) })],
  ['send_now', () => utilities.send_now({ opId: 1 })],
  ['send_cancel', () => api.send_cancel({ opId: 1 })],
])('%s gets the arguments it takes', async (command, call) => {
  await call();
  const [name, args] = invoke.mock.calls[0] as [string, Record<string, unknown>];
  expect(name).toBe(command);
  const takes = parameters(command);
  expect(Object.keys(args).filter((k) => !takes.has(k))).toEqual([]);
  const missing = [...takes].filter(([k, optional]) => !optional && !(k in args));
  expect(missing).toEqual([]);
});

it('describes a chosen time with the fields Rust reads', () => {
  const body = /pub struct ScheduleRequest \{([\s\S]*?)\n\}/.exec(rust('send_later.rs'))?.[1] ?? '';
  const fields = [...body.matchAll(/pub (\w+):/g)].map((m) => camel(m[1]));
  expect(Object.keys(scheduleRequest(choice)).sort()).toEqual(fields.sort());
});
