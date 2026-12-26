import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { Plus } from 'lucide-react';
import { toast } from 'sonner';
import { useSettings } from '../../stores/settingsStore';
import { Button } from '../../ui/Button';
import { gallery } from './gallery';
import sift from './sift.json';
import { PARTS, parseTheme, shareTheme, tokens, type Palette, type Theme } from './theme';
import '../../styles/themes.css';

const LABELS: Record<keyof Palette, string> = {
  background: 'Background',
  text: 'Text',
  sidebar: 'Sidebar',
  accent: 'Accent',
};
const MODES = ['light', 'dark'] as const;

/** Sift's own colours, for the first card and for a new theme. In use they
 * come from tokens.css. */
const SIFT: Theme = sift;

/** Settings → Appearance: the colours of the app, and making your own. */
export function ThemePicker() {
  const current = useSettings((s) => s.settings.colorTheme);
  const own = useSettings((s) => s.settings.customThemes);
  const accent = useSettings((s) => s.settings.accent);
  const { set } = useSettings.getState();
  const dark = document.documentElement.dataset.theme === 'dark';

  const choose = (theme: Theme | null) =>
    void set({
      colorTheme: theme,
      // A theme comes with its accent; Sift's own colours have none to follow.
      accent: theme ? 'theme' : accent === 'theme' ? 'blue' : accent,
    });
  const add = (theme: Theme) => {
    const named = { ...theme, name: freeName(theme.name, own) };
    void set({ customThemes: [...own, named], colorTheme: named, accent: 'theme' });
  };
  // The editor of a theme that was just made comes into view by itself.
  const [made, setMade] = useState(false);
  const mine = own.find((t) => t.name === current?.name);

  return (
    <div className="sift-themes">
      <div className="sift-themes-grid" role="group" aria-label="Colors">
        <ThemeCard theme={SIFT} selected={!current} dark={dark} onChoose={() => choose(null)} />
        {[...gallery, ...own].map((theme) => (
          <ThemeCard
            key={theme.name}
            theme={theme}
            selected={current?.name === theme.name}
            dark={dark}
            onChoose={() => choose(theme)}
          />
        ))}
        <button
          className="sift-theme-new"
          onClick={() => {
            setMade(true);
            add({ ...(current ?? SIFT), name: 'My theme' });
          }}
        >
          <Plus size={16} aria-hidden />
          Make your own
        </button>
      </div>
      {mine && (
        <ThemeEditor key={mine.name} theme={mine} own={own} arrive={made} onGone={() => choose(null)} />
      )}
      <PasteTheme onTheme={add} />
    </div>
  );
}

function freeName(name: string, own: Theme[]): string {
  const taken = new Set(['Sift', ...gallery.map((t) => t.name), ...own.map((t) => t.name)]);
  let free = name;
  for (let n = 2; taken.has(free); n++) free = `${name} ${n}`;
  return free;
}

function ThemeCard({
  theme,
  selected,
  dark,
  onChoose,
}: {
  theme: Theme;
  selected: boolean;
  dark: boolean;
  onChoose: () => void;
}) {
  // A theme made for the other mode only is shown in that one.
  const shown = theme[dark ? 'dark' : 'light'] ? dark : !dark;
  const palette = theme[shown ? 'dark' : 'light']!;
  return (
    <button className="sift-theme-card" aria-pressed={selected} onClick={onChoose}>
      <span className="sift-theme-preview" style={tokens(palette, shown) as CSSProperties} aria-hidden>
        <i />
        <i />
        <i />
        <i />
      </span>
      {theme.name}
    </button>
  );
}

function ThemeEditor({
  theme,
  own,
  arrive,
  onGone,
}: {
  theme: Theme;
  own: Theme[];
  arrive: boolean;
  onGone: () => void;
}) {
  const { set, setLocal } = useSettings.getState();
  const [name, setName] = useState(theme.name);
  const saving = useRef<ReturnType<typeof setTimeout>>(undefined);
  const replace = (next: Theme) => ({
    customThemes: own.map((t) => (t.name === theme.name ? next : t)),
    colorTheme: next,
  });
  // A colour well reports every step of a drag: show each, keep the last.
  const change = (next: Theme) => {
    setLocal(replace(next));
    clearTimeout(saving.current);
    saving.current = setTimeout(() => void set(replace(next)), 300);
  };
  useEffect(() => () => clearTimeout(saving.current), []);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (arrive) box.current?.scrollIntoView({ block: 'nearest' });
  }, [arrive]);
  const rename = () => {
    const wanted = name.trim().slice(0, 40);
    if (!wanted || wanted === theme.name) return setName(theme.name);
    const others = own.filter((t) => t.name !== theme.name);
    void set(replace({ ...theme, name: freeName(wanted, others) }));
  };

  return (
    <div className="sift-theme-editor" ref={box}>
      <div>
        <input
          className="sift-field"
          aria-label="Name of the theme"
          value={name}
          maxLength={40}
          onChange={(e) => setName(e.target.value)}
          onBlur={rename}
          onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
        />
        <Button
          size="sm"
          variant="ghost"
          onClick={() =>
            void navigator.clipboard.writeText(shareTheme(theme)).then(
              () => toast('Copied. Anybody can paste it here.'),
              () => toast.error('Couldn’t copy the theme'),
            )
          }
        >
          Copy to share
        </Button>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            onGone();
            void set({ customThemes: own.filter((t) => t.name !== theme.name) });
          }}
        >
          Delete
        </Button>
      </div>
      <table>
        <thead>
          <tr>
            <td />
            {PARTS.map((part) => (
              <th key={part} scope="col">
                {LABELS[part]}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {MODES.map((mode) => {
            const palette = theme[mode];
            return (
              <tr key={mode}>
                <th scope="row">{mode === 'light' ? 'Light' : 'Dark'}</th>
                {palette ? (
                  PARTS.map((part) => (
                    <td key={part}>
                      <input
                        type="color"
                        aria-label={`${LABELS[part]}, ${mode}`}
                        value={palette[part]}
                        onChange={(e) => change({ ...theme, [mode]: { ...palette, [part]: e.target.value } })}
                      />
                    </td>
                  ))
                ) : (
                  <td colSpan={PARTS.length}>
                    Uses Sift’s own.{' '}
                    <button className="sift-link" onClick={() => change({ ...theme, [mode]: SIFT[mode] })}>
                      Add
                    </button>
                  </td>
                )}
              </tr>
            );
          })}
        </tbody>
      </table>
      <p>Sift works out the other shades and changes them where text would be hard to read.</p>
    </div>
  );
}

function PasteTheme({ onTheme }: { onTheme: (theme: Theme) => void }) {
  const [text, setText] = useState('');
  const [failed, setFailed] = useState(false);
  return (
    <form
      className="sift-theme-paste"
      onSubmit={(e) => {
        e.preventDefault();
        const theme = parseTheme(text);
        setFailed(!theme);
        if (!theme) return;
        onTheme(theme);
        setText('');
      }}
    >
      <input
        className="sift-field"
        aria-label="Theme to add"
        placeholder="Paste a theme somebody shared"
        spellCheck={false}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setFailed(false);
        }}
      />
      <Button type="submit" disabled={!text.trim()}>
        Add
      </Button>
      {failed && (
        <p role="alert">
          That isn’t a theme. It needs four colors, such as #fff, for background, text, sidebar and accent.
        </p>
      )}
    </form>
  );
}
