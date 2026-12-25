import { create } from 'zustand';
import { calendar, type CalendarStatus } from './ipc';

interface CalendarState {
  status: CalendarStatus | null;
  /** Grows whenever a calendar may say something new. */
  version: number;
  load: () => Promise<void>;
  apply: (status: CalendarStatus) => void;
}

export const useCalendar = create<CalendarState>((set) => ({
  status: null,
  version: 0,
  load: async () => {
    try {
      const status = await calendar.status();
      set((s) => ({ status, version: s.version + 1 }));
    } catch {
      // Without a status the calendar simply stays out of the way.
    }
  },
  apply: (status) => set((s) => ({ status, version: s.version + 1 })),
}));

export const hasCalendar = (s: Pick<CalendarState, 'status'>): boolean => !!s.status?.calendars.length;
