const KEY = 'sift-news';
/** What the card in the sidebar is about. A new one is shown once. */
const EDITION = '2.5';

export function newsUnseen(): boolean {
  try {
    return localStorage.getItem(KEY) !== EDITION;
  } catch {
    return false;
  }
}

/** Read, or everything is new to them anyway. */
export function newsSeen(): void {
  try {
    localStorage.setItem(KEY, EDITION);
  } catch {
    // Then it is shown once more.
  }
}
