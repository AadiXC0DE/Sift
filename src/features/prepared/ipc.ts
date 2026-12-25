import { call } from '../../app/ipc/commands';
import type { GestureTarget } from '../../app/ipc/types';
import type { AiStatus } from '../ai/ipc';

/** Mirrors `src-tauri/src/commands/prepared.rs`. */
export const prepared = {
  done: (targets: GestureTarget[], done: boolean) => call<void>('prepared_done', { targets, done }),
  retry: () => call<AiStatus>('prepared_retry'),
};
