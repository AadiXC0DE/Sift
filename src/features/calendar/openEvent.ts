import { create } from 'zustand';
import { useUi } from '../../stores/uiStore';
import { dayKey, startOfDay } from './days';
import type { AgendaEvent } from './ipc';

/** How far the agenda goes, today included. */
export const DAYS = 8;

/** Which event is open. Kept, so reading a message full width does not lose it. */
export const useOpenEvent = create<{ key: string | null; preparing: boolean }>(() => ({
  key: null,
  preparing: false,
}));

type Shown = Pick<AgendaEvent, 'calendarId' | 'uid' | 'start' | 'firstDay' | 'lastDay'>;
const todayKey = () => dayKey(new Date());

export const rowKey = (e: Pick<AgendaEvent, 'calendarId' | 'uid' | 'start'>, day: string) =>
  `${e.calendarId}/${e.uid}/${e.start}/${day}`;

/** Whether the agenda goes far enough to show an event. */
export const inAgenda = (e: Shown): boolean =>
  e.lastDay >= todayKey() && e.firstDay < dayKey(new Date(startOfDay(Date.now(), DAYS)));

/** Open the agenda at an event. */
export function showEvent(e: Shown): void {
  const day = e.firstDay > todayKey() ? e.firstDay : todayKey();
  useOpenEvent.setState({ key: rowKey(e, day), preparing: false });
  useUi.getState().setUtility('calendar');
}
