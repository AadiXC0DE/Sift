import { startServerSearch, useSearch } from '../../stores/searchStore';
import { Spinner } from '../../ui/Spinner';
import { AiError } from '../ai/AiError';
import { describeSearches, describeSources } from '../ai/answer';
import { AnswerText } from '../ai/AnswerText';
import { aiName, useAi } from '../ai/aiStore';
import { openSource } from '../ai/Sources';
import { askMail, isQuestion, useAnswer } from './answerStore';
import { LedgerList } from './LedgerList';

/** Above the search results: the answer, when a question was searched for. */
export function Answer() {
  const provider = useAi((s) => s.status?.provider);
  const { query, scope } = useSearch();
  const { question, state, text, searches, sources, ledger, reading, error } = useAnswer();
  if (!provider) return null;
  if (scope === 'local') {
    if (!isQuestion(query)) return null;
    return (
      <div className="sift-search-answer">
        <button className="sift-link" onClick={() => void askMail(query)}>
          Press Enter to have {aiName(provider)} answer this from your mail
        </button>
      </div>
    );
  }
  if (scope !== 'answer') return null;
  const waiting = reading
    ? `Reading ${reading.total} messages…`
    : sources.length
      ? `Reading ${describeSources(sources)}…`
      : searches.length
        ? 'Searching your mail…'
        : 'Working out what to search for…';
  return (
    <section className="sift-search-answer" aria-label="Answer" aria-busy={state === 'running'}>
      {ledger && <LedgerList key={question} ledger={ledger} />}
      {text && !ledger && <AnswerText text={text} sources={sources} onSource={openSource} named />}
      {state === 'running' && !text && (
        <p className="sift-ai-wait" role="status">
          <Spinner size={12} /> {waiting}
          {reading && (
            <progress aria-label="Messages read" value={reading.done} max={reading.total}>
              {reading.done} of {reading.total}
            </progress>
          )}
        </p>
      )}
      {error && <AiError error={error} onRetry={() => void askMail(question)} />}
      {state === 'done' && (
        <footer>
          {ledger ? `Found by ${aiName(provider)} in ${ledger.read} messages, added up by Sift.` : ''}
          {!ledger && `Written by ${aiName(provider)}. It can miss things.`}
          {ledger?.more && ' There is more mail that matches: ask about a shorter time to be sure.'}
          {searches.length > 0 && ` Searched for ${describeSearches(searches)}.`}{' '}
          <button className="sift-link" onClick={startServerSearch}>
            Search Gmail instead
          </button>
        </footer>
      )}
    </section>
  );
}
