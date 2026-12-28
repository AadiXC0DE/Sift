/** Stands in for `faces`: the logos drawn for the demo mailbox. */
import faces from '../../src-tauri/assets/demo-faces.json';
import type { FixtureDb } from './dataset';

const known = new Map(faces.map((f) => [f.domain, f]));

/** The organization whose logo mail from an address may carry. */
export function faceOf(address: string, labels: string[]): { face?: string } {
  const domain = address.split('@')[1];
  return known.has(domain) && !labels.includes('SPAM') && !labels.includes('TRASH') ? { face: domain } : {};
}

/** Those that a test holds back until it lets them come in. */
let held: string[] = [];

export function facesCommands(database: () => FixtureDb) {
  return {
    faces_known: () =>
      database().scenario === 'demo' && database().settings.showLogos
        ? faces.filter((f) => !held.includes(f.domain))
        : [],
  };
}

export const facesControl = (emit: (event: string, payload: unknown) => void) => ({
  hold: (domains: string[]) => {
    held = domains;
    emit('faces:changed', { found: [], gone: domains });
  },
  /** They were found on their sites just now. */
  arrive: () => {
    const found = held.flatMap((d) => known.get(d) ?? []);
    held = [];
    emit('faces:changed', { found, gone: [] });
  },
});
