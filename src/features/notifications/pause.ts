import { useEffect, useState } from 'react';
import { useSettings } from '../../stores/settingsStore';

export type Pause = 'hour' | 'evening' | 'tomorrow';

/** When a pause ends. The evening is 6 PM, the morning 8 AM. */
export function pauseEnd(kind: Pause, now: number): number {
  if (kind === 'hour') return now + 3_600_000;
  const d = new Date(now);
  if (kind === 'evening') return new Date(d.getFullYear(), d.getMonth(), d.getDate(), 18).getTime();
  // At night, tomorrow morning is the one that comes next.
  const day = d.getHours() < 5 ? 0 : 1;
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + day, 8).getTime();
}

export const pauseNotifications = (until: number): void =>
  void useSettings.getState().set({ notificationsPausedUntil: until });

/** Until when nothing is announced, or 0. */
export function usePausedUntil(): number {
  const until = useSettings((s) => s.settings.notificationsPausedUntil) || 0;
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (until <= Date.now()) return setNow(Date.now());
    const look = () => setNow(Date.now());
    const timer = setTimeout(look, until - Date.now() + 50);
    // A computer that slept doesn't notice that a timer is over.
    window.addEventListener('focus', look);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('focus', look);
    };
  }, [until]);
  return until > now ? until : 0;
}
