import { platformWords } from '../../lib/platform';
import { Check } from 'lucide-react';
import React, { useEffect, useRef, useState } from 'react';
import { api } from '../../app/ipc/commands';
import { useSetup } from '../../stores/setupStore';
import { Button } from '../../ui/Button';
import { groupAppPassword, isValidAppPassword, looksLikeAppPassword } from './appPassword';

const TWO_STEP_URL = 'https://myaccount.google.com/signinoptions/two-step-verification';
const APP_PASSWORDS_URL = 'https://myaccount.google.com/apppasswords';

function Row({ n, done, children }: { n: number; done: boolean; children: React.ReactNode }) {
  return (
    <li>
      <span className="num" aria-label={done ? `step ${n} done` : `step ${n}`} data-done={done || undefined}>
        {done ? <Check size={14} strokeWidth={2.5} /> : n}
      </span>
      <div>{children}</div>
    </li>
  );
}

export function StepAppPassword() {
  const email = useSetup((s) => s.email);
  const set = useSetup((s) => s.set);
  const [raw, setRaw] = useState('');
  const [touched2Step, setTouched2Step] = useState(false);
  const [touchedAppPw, setTouchedAppPw] = useState(false);
  const [showWhy, setShowWhy] = useState(false);
  const [hint, setHint] = useState<string | null>(null);
  const [undone, setUndone] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  // Clipboard assist: only on Step C, only while focused, never logged.
  useEffect(() => {
    async function onFocus() {
      try {
        const text = await navigator.clipboard.readText();
        if (!undone && text && looksLikeAppPassword(text) && !raw) {
          setRaw(text.trim());
          setHint('Pasted from your clipboard');
        }
      } catch {
        // Clipboard unavailable (permissions) - user pastes manually.
      }
    }
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [undone, raw]);

  const valid = isValidAppPassword(raw);

  function open(url: string) {
    void api.app_open_url(url);
  }

  return (
    <>
      <h1>Get an app password</h1>
      <p>
        For {email}.{' '}
        <button className="sift-link" onClick={() => set({ step: 'email' })}>
          Change
        </button>
      </p>
      <ol>
        <Row n={1} done={touched2Step}>
          <span>Turn on 2-Step Verification, unless it’s already on.</span>
          <div>
            <Button
              onClick={() => {
                setTouched2Step(true);
                open(TWO_STEP_URL);
              }}
            >
              Open 2-Step Verification
            </Button>
            <Button variant="ghost" onClick={() => setTouched2Step(true)}>
              It’s on
            </Button>
          </div>
        </Row>
        <Row n={2} done={touchedAppPw}>
          <span>
            Create an app password named <strong>Sift</strong>, and copy the 16 letters Google shows you.
          </span>
          <Button
            onClick={() => {
              setTouchedAppPw(true);
              open(APP_PASSWORDS_URL);
            }}
            style={{ alignSelf: 'flex-start' }}
          >
            Open App passwords
          </Button>
        </Row>
        <Row n={3} done={valid}>
          <span>Paste them here.</span>
          <input
            ref={inputRef}
            value={groupAppPassword(raw) || raw}
            onChange={(e) => {
              setRaw(e.target.value);
              setHint(null);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && valid) set({ step: 'connecting', appPassword: raw });
              if (e.key === 'Escape') set({ step: 'email' });
            }}
            placeholder="abcd efgh ijkl mnop"
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            aria-label="16-letter app password"
            className="sift-field"
            style={{ fontFamily: 'var(--font-mono)', letterSpacing: '0.06em' }}
          />
          {hint && (
            <small>
              {hint}.{' '}
              <button
                onClick={() => {
                  setRaw('');
                  setHint(null);
                  setUndone(true);
                }}
                className="sift-link"
              >
                Undo
              </button>
            </small>
          )}
          <Button
            variant="primary"
            disabled={!valid}
            onClick={() => set({ step: 'connecting', appPassword: raw })}
            style={{ alignSelf: 'flex-start' }}
          >
            Connect
          </Button>
        </Row>
      </ol>
      <button className="sift-link" onClick={() => setShowWhy((v) => !v)} aria-expanded={showWhy}>
        Why an app password?
      </button>
      {showWhy && (
        <p>
          Google lets you give one app its own password instead of your real one. It only works for Sift, you
          can revoke it any time on the same page, and Sift keeps it in your {platformWords().secretStore}. It
          is sent only to Google.
        </p>
      )}
    </>
  );
}
