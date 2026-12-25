import { useEffect, useRef, useState } from 'react';
import { api } from '../../app/ipc/commands';
import { useSetup } from '../../stores/setupStore';
import { Button } from '../../ui/Button';

export function StepEmail() {
  const email = useSetup((s) => s.email);
  const set = useSetup((s) => s.set);
  const [value, setValue] = useState(email);
  const [checking, setChecking] = useState(false);
  const [showAnyway, setShowAnyway] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  async function cont(next?: string) {
    const addr = (next ?? value).trim();
    if (!addr.includes('@')) return;
    setChecking(true);
    try {
      const hosted = await api.accounts_probe_email(addr).catch(() => null);
      set({ email: addr, googleHosted: hosted });
      if (hosted === false) {
        setShowAnyway(true);
        setChecking(false);
        return;
      }
      set({ step: 'app-password' });
    } finally {
      setChecking(false);
    }
  }

  return (
    <>
      <h1>Which account?</h1>
      <input
        ref={inputRef}
        value={value}
        onChange={(e) => {
          setValue(e.target.value);
          setShowAnyway(false);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') void cont();
          if (e.key === 'Escape') set({ step: 'welcome' });
        }}
        placeholder="you@gmail.com"
        inputMode="email"
        autoComplete="email"
        aria-label="Your address"
        className="sift-field"
      />
      {showAnyway && (
        <p>
          This address doesn’t seem to be on Google. Sift works with Gmail and Google Workspace.{' '}
          <button
            onClick={() => {
              set({ email: value.trim(), step: 'app-password' });
            }}
            className="sift-link"
          >
            Try anyway
          </button>
        </p>
      )}
      <div>
        <Button variant="primary" onClick={() => void cont()} disabled={!value.includes('@') || checking}>
          Continue
        </Button>
        <Button variant="ghost" onClick={() => set({ step: 'welcome' })}>
          Back
        </Button>
      </div>
    </>
  );
}
