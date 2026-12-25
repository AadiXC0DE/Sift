import { useEffect } from 'react';
import { Spinner } from '../../ui/Spinner';
import { AiError } from './AiError';
import { AnswerText } from './AnswerText';
import { useAiFor } from './aiStore';
import { useAiRun } from './useAiRun';

/** The system's language by its English name, which is what models know best. */
export const ownLanguage = (): string =>
  new Intl.DisplayNames(['en'], { type: 'language' }).of(navigator.language.split('-')[0]) ?? 'English';

const finished = new Map<string, string>();

/** One message in the user's language, shown in its place. */
export function Translation({
  accountId,
  messageId,
  onClose,
}: {
  accountId: string;
  messageId: string;
  onClose: () => void;
}) {
  const name = useAiFor(accountId);
  const key = `${accountId}/${messageId}`;
  const { start, state, text, error } = useAiRun();
  const ask = async () => {
    const output = await start({ kind: 'translate', accountId, messageId, language: ownLanguage() });
    if (output) finished.set(key, output.text);
  };
  useEffect(() => {
    if (!finished.has(key)) void ask();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  const shown = finished.get(key) ?? text;
  return (
    <section className="sift-translation" aria-label="Translation" aria-busy={state === 'running'}>
      {shown && <AnswerText text={shown} />}
      {!shown && state === 'running' && (
        <p className="sift-ai-wait" role="status">
          <Spinner size={12} /> Translating…
        </p>
      )}
      {error && <AiError error={error} onRetry={() => void ask()} />}
      <footer>
        {shown && <span>Translated by {name ?? 'AI'}</span>}
        <button className="sift-link" onClick={onClose}>
          Show original
        </button>
      </footer>
    </section>
  );
}
