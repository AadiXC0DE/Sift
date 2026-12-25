import { startServerSearch, useSearch } from '../../stores/searchStore';
import { Spinner } from '../../ui/Spinner';
import { AiError } from '../ai/AiError';
import { describeSearches, describeSources } from '../ai/answer';
import { AnswerText } from '../ai/AnswerText';
import { aiName, useAi } from '../ai/aiStore';
import { openSource } from '../ai/Sources';
import { askMail, isQuestion, useAnswer } from './answerStore';

/** Above the search results: the answer, when a question was searched for. */
export function Answer() {
  const provider = useAi((s) => s.status?.provider);
  const { query, scope } = useSearch();
  const { question, state, text, searches, sources, error } = useAnswer();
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
  const waiting = sources.length
    ? `Reading ${describeSources(sources)}…`
    : searches.length
      ? 'Searching your mail…'
      : 'Working out what to search for…';
  return (
    <section className="sift-search-answer" aria-label="Answer" aria-busy={state === 'running'}>
      {text && <AnswerText text={text} sources={sources} onSource={openSource} named />}
      {state === 'running' && !text && (
        <p className="sift-ai-wait" role="status">
          <Spinner size={12} /> {waiting}
        </p>
      )}
      {error && <AiError error={error} onRetry={() => void askMail(question)} />}
      {state === 'done' && (
        <footer>
          Written by {aiName(provider)}. It can miss things.
          {searches.length > 0 && ` Searched for ${describeSearches(searches)}.`}{' '}
          <button className="sift-link" onClick={startServerSearch}>
            Search Gmail instead
          </button>
        </footer>
      )}
    </section>
  );
}
