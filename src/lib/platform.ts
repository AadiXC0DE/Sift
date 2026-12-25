/**
 * The desktop platform the app runs on.
 *
 * Tauri sets `TAURI_ENV_PLATFORM` for its own builds, so packaged apps never
 * depend on a user-agent string. Plain browser sessions (tests, previews) fall
 * back to the user agent and then to macOS.
 */
export type Platform = 'macos' | 'windows' | 'linux';

export function detectPlatform(env: string | undefined, userAgent: string): Platform {
  if (env === 'darwin') return 'macos';
  if (env === 'windows') return 'windows';
  if (env === 'linux') return 'linux';
  if (userAgent.includes('Windows')) return 'windows';
  if (userAgent.includes('Linux') || userAgent.includes('X11')) return 'linux';
  return 'macos';
}

let current: Platform = detectPlatform(
  import.meta.env.TAURI_ENV_PLATFORM as string | undefined,
  typeof navigator === 'undefined' ? '' : navigator.userAgent,
);

if (typeof document !== 'undefined') document.documentElement.dataset.platform = current;

export const platform = (): Platform => current;
export const isMac = (): boolean => current === 'macos';

/** Tests and the browser fixture choose a platform explicitly. */
export function setPlatform(next: Platform): void {
  current = next;
  document.documentElement.dataset.platform = next;
}

/** Nouns that differ between desktops, kept in one place so copy stays honest. */
export function platformWords(): { device: string; secretStore: string; badge: string } {
  switch (current) {
    case 'windows':
      return { device: 'PC', secretStore: 'Windows Credential Manager', badge: 'Taskbar badge' };
    case 'linux':
      return { device: 'computer', secretStore: 'system keyring', badge: 'Launcher badge' };
    default:
      return { device: 'Mac', secretStore: 'Mac’s Keychain', badge: 'Dock badge' };
  }
}
