/** The themes that come with Sift. To add one, put a file in `gallery/`. */
import { readTheme, type Theme } from './theme';

const files = import.meta.glob<unknown>('./gallery/*.json', { eager: true, import: 'default' });

export const gallery: Theme[] = Object.values(files)
  .map(readTheme)
  .filter((t): t is Theme => t !== null)
  .sort((a, b) => a.name.localeCompare(b.name));
