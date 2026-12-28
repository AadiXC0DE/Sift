import { create } from 'zustand';
import { call } from '../../app/ipc/commands';

/** Mirrors `src-tauri/src/faces/store.rs`. */
interface Face {
  domain: string;
  /** What to put behind it: see `picture::Look`. */
  look: string;
  /** A PNG in base64. */
  png: string;
}
export interface FacesChange {
  found: Face[];
  gone: string[];
}

export interface Logo {
  src: string;
  look: string;
  /** It has just come in, and may be on the screen already as initials. */
  isNew?: boolean;
}

interface FacesState {
  /** By domain. All of them are here, so a row never has to ask for its own. */
  known: Record<string, Logo>;
  /** Until then a row that will have a logo shows neither that nor initials. */
  loaded: boolean;
  load: () => Promise<void>;
  change: (change: FacesChange) => void;
  forget: () => void;
}

/** A little longer than the logo takes to fade in. */
const NEW_FOR_MS = 400;

const logo = (face: Face, isNew = false): Logo => ({
  src: `data:image/png;base64,${face.png}`,
  look: face.look,
  ...(isNew && { isNew }),
});

export const useFaces = create<FacesState>((set, get) => ({
  known: {},
  loaded: false,
  load: async () => {
    const faces = await call<Face[]>('faces_known').catch(() => []);
    set({ known: Object.fromEntries(faces.map((f) => [f.domain, logo(f)])), loaded: true });
  },
  change: ({ found, gone }) => {
    const known = { ...get().known };
    for (const domain of gone) delete known[domain];
    for (const face of found) known[face.domain] = logo(face, true);
    set({ known });
    // A row that scrolls into view later has it from the start.
    window.setTimeout(() => {
      const settled = { ...get().known };
      for (const { domain } of found)
        if (settled[domain]) settled[domain] = { ...settled[domain], isNew: false };
      set({ known: settled });
    }, NEW_FOR_MS);
  },
  forget: () => set({ known: {} }),
}));

/**
 * Whether an address belongs to the organization a row may carry the logo of.
 * The row says it for the conversation; the picture is of one of the people
 * in it.
 */
export function isFrom(address: string, domain: string): boolean {
  const host = address.slice(address.lastIndexOf('@') + 1).toLowerCase();
  return host === domain || host.endsWith(`.${domain}`);
}
