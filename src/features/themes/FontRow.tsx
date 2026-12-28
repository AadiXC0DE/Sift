import { useEffect, useId, useRef, useState, type FormEvent } from 'react';
import { fontName, isBuiltIn, isInstalled } from '../../lib/fonts';
import { useSettings } from '../../stores/settingsStore';
import { Button } from '../../ui/Button';
import { Segmented } from '../../ui/Segmented';

/** Settings → Appearance: the font of the app, also one the user has installed. */
export function FontRow() {
  const font = useSettings((s) => s.settings.uiFont);
  const set = useSettings((s) => s.set);
  const own = isBuiltIn(font) ? '' : font;
  const [open, setOpen] = useState(!!own);
  const [name, setName] = useState(own);
  const [error, setError] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const asked = useRef(false);
  const id = useId();
  // The row can come up below the edge, and grows with what it has to say.
  useEffect(() => {
    if (open && asked.current) field.current?.focus({ preventScroll: true });
  }, [open]);
  useEffect(() => {
    if (open && asked.current) field.current?.form?.scrollIntoView?.({ block: 'nearest' });
  }, [open, error]);

  const choose = (next: string) => {
    setError(null);
    if (next === 'other') {
      asked.current = true;
      setOpen(true);
      return;
    }
    setOpen(false);
    setName('');
    void set({ uiFont: next });
  };
  const use = (e: FormEvent) => {
    e.preventDefault();
    const next = fontName(name);
    if (!next) {
      setError('A name has only letters, digits, spaces and hyphens.');
    } else if (isBuiltIn(next)) {
      choose(next);
    } else if (!isInstalled(next)) {
      setError(`“${next}” isn’t installed here.`);
    } else {
      setError(null);
      setName(next);
      void set({ uiFont: next });
    }
  };
  return (
    <>
      <div className="sift-setting">
        <span>Font</span>
        <Segmented
          value={open ? 'other' : font}
          onChange={choose}
          options={[
            { value: 'system', label: 'System' },
            { value: 'inter', label: 'Inter' },
            { value: 'geist', label: 'Geist' },
            { value: 'other', label: 'Other…' },
          ]}
        />
      </div>
      {open && (
        <form className="sift-setting sift-font-other" onSubmit={use}>
          <span>
            <label htmlFor={id}>Name of the font</label>
            {error ? (
              <small role="alert">{error}</small>
            ) : (
              <small>{own ? `Sift uses ${own}.` : 'Any font that is installed on this computer.'}</small>
            )}
          </span>
          <div>
            <input
              id={id}
              ref={field}
              className="sift-field"
              spellCheck={false}
              autoComplete="off"
              maxLength={60}
              value={name}
              aria-invalid={!!error || undefined}
              placeholder="Georgia"
              onChange={(e) => {
                setName(e.target.value);
                setError(null);
              }}
            />
            <Button type="submit" disabled={!name.trim() || name.trim() === own}>
              Use
            </Button>
          </div>
        </form>
      )}
    </>
  );
}
