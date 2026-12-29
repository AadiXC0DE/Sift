import { useEffect, useState } from 'react';
import { api } from '../../app/ipc/commands';
import { useSetup } from '../../stores/setupStore';
import { StepAppPassword } from './StepAppPassword';
import { StepConnecting } from './StepConnecting';
import { StepEmail } from './StepEmail';
import { StepWelcome } from './StepWelcome';

const ORDER = ['welcome', 'email', 'app-password', 'connecting'] as const;

export function Wizard({
  onDone,
  onCancel,
}: {
  onDone: () => void;
  /** Only when there is a mailbox to go back to. */
  onCancel?: () => void;
}) {
  const step = useSetup((s) => s.step);
  const set = useSetup((s) => s.set);
  const [visible, setVisible] = useState(true);

  useEffect(() => {
    api
      .system_info()
      .then((info) => set({ oauthAvailable: info.oauth_available }))
      .catch(() => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    // 200ms cross-fade (opacity + 8px translate); instant under reduced motion.
    if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) return;
    setVisible(false);
    const t = setTimeout(() => setVisible(true), 10);
    return () => clearTimeout(t);
  }, [step]);

  const at = ORDER.indexOf(step);

  return (
    <div className="sift-setup">
      <Rise at={at} />
      {onCancel && (
        <button className="sift-text-btn" onClick={onCancel}>
          Cancel
        </button>
      )}
      <main data-entering={!visible || undefined}>
        {at > 0 && at < 3 && (
          <p className="sift-setup-steps">
            <i data-done />
            <i data-done={at > 1 || undefined} />
            Step {at} of 2
          </p>
        )}
        {step === 'welcome' && <StepWelcome />}
        {step === 'email' && <StepEmail />}
        {step === 'app-password' && <StepAppPassword />}
        {step === 'connecting' && <StepConnecting onDone={onDone} />}
      </main>
    </div>
  );
}

/** Behind the card: with every step the sun is a little higher. */
function Rise({ at }: { at: number }) {
  return (
    <svg className="sift-setup-sky" viewBox="0 0 1200 420" preserveAspectRatio="xMidYMax slice" aria-hidden>
      <defs>
        <clipPath id="sift-setup-above">
          <rect x="-1200" y="-800" width="3600" height="1100" />
        </clipPath>
      </defs>
      <g clipPath="url(#sift-setup-above)">
        <g style={{ transform: `translateY(${-at * 62}px)` }}>
          <circle cx="600" cy="300" r="250" />
          <circle cx="600" cy="300" r="180" />
        </g>
      </g>
      <path d="M-1200 300.500H2400M-200 330.500H1400M120 360.500H1080M330 390.500H870" />
    </svg>
  );
}
