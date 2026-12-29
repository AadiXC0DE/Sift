import { create } from 'zustand';
import type { ThreadRef } from '../../app/ipc/types';

/** A conversation that was asked for in order to answer it, once it is there. */
export const useAnswerNext = create<{
  next: (ThreadRef & { mode: 'reply' | 'reply_all' | 'forward' }) | null;
}>(() => ({ next: null }));
