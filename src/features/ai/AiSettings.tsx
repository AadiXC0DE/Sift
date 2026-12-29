import { Fragment, useEffect, useRef, useState } from 'react';
import { api } from '../../app/ipc/commands';
import { readSiftError } from '../../lib/siftError';
import { useAccounts } from '../../stores/accountsStore';
import { useUi } from '../../stores/uiStore';
import { Button } from '../../ui/Button';
import { Spinner } from '../../ui/Spinner';
import { Switch } from '../../ui/Switch';
import { AiError, CHATGPT_USAGE } from './AiError';
import { aiName, useAi } from './aiStore';
import { ChatGptMark } from './ChatGptMark';
import { OtherApps } from './OtherApps';
import { PrepareSettings } from '../prepared/PrepareSettings';
import { Lessons } from './Lessons';
import { useAiRun } from './useAiRun';
import { ai, type AiConnection, type AiModel, type AiStatus } from './ipc';

const KEYS = [
  { value: 'anthropic', label: 'Anthropic', url: 'https://platform.claude.com/settings/keys' },
  { value: 'openai', label: 'OpenAI', url: 'https://platform.openai.com/api-keys' },
  { value: 'gemini', label: 'Google Gemini', url: 'https://aistudio.google.com/apikey' },
] as const;
const CLAUDE_CODE = 'https://claude.com/claude-code';
const HOW_IT_WORKS = 'https://github.com/AadiXC0DE/Sift/blob/main/docs/ai.md';

const openUrl = (url: string): void => void api.app_open_url(url).catch(() => {});

/** Settings → AI: choose whose AI Sift uses, and what it may see. */
export function AiSettings() {
  const status = useAi((s) => s.status);
  useEffect(() => {
    void useAi.getState().load();
  }, []);
  if (!status) return <Spinner />;
  return (
    <div className="sift-ai-settings">
      {status.provider ? <Connected status={status} /> : <ChooseAi status={status} />}
      <MayRead status={status} />
      <OtherApps />
    </div>
  );
}

/** The accounts any AI may read, Sift's own and other apps. */
function MayRead({ status }: { status: AiStatus }) {
  const accounts = useAccounts((s) => s.accounts);
  const [error, setError] = useState<string | null>(null);
  const exclude = (excludedAccounts: string[]) =>
    ai.update({ excludedAccounts }).then(useAi.getState().apply, (e) => setError(readSiftError(e).message));
  if (accounts.length === 0) return null;
  return (
    <>
      <div className="sift-ai-style">
        Mail an AI may read
        <small>Nothing from an account that is off is ever sent to an AI.</small>
      </div>
      {error && <p role="alert">{error}</p>}
      {accounts.map((a) => (
        <div key={a.id} className="sift-setting">
          <span>{a.email}</span>
          <Switch
            checked={!status.excludedAccounts.includes(a.id)}
            ariaLabel={`Use AI with ${a.email}`}
            onChange={(on) =>
              void exclude(
                on ? status.excludedAccounts.filter((id) => id !== a.id) : [...status.excludedAccounts, a.id],
              )
            }
          />
        </div>
      ))}
    </>
  );
}

/** Every way to connect one. */
export function ChooseAi({ status, intro = true }: { status: AiStatus; intro?: boolean }) {
  const notice = useAi((s) => s.notice);
  const [connecting, setConnecting] = useState<AiConnection['provider'] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [key, setKey] = useState('');
  const [keyFor, setKeyFor] = useState<(typeof KEYS)[number]['value']>('anthropic');
  const [address, setAddress] = useState('http://localhost:11434/v1');
  const id = useRef('');

  const connect = async (connection: AiConnection) => {
    setError(null);
    setConnecting(connection.provider);
    id.current = crypto.randomUUID();
    try {
      const next = await ai.connect(id.current, connection);
      useAi.getState().apply(next);
      // The question what it may do comes next, and wants the screen.
      if (next.needsSetup) useUi.getState().closeSettings();
    } catch (e) {
      const { code, message } = readSiftError(e);
      if (code !== 'ai_cancelled') setError(message);
      setConnecting(null);
    }
  };
  const cancel = () => void ai.cancel(id.current).catch(() => {});
  // Leaving the page gives up on a sign-in that is still open in the browser.
  useEffect(() => () => void (id.current && ai.cancel(id.current).catch(() => {})), []);

  const busy = connecting !== null;
  const keySource = KEYS.find((k) => k.value === keyFor)!;
  return (
    <>
      {intro && (
        <p>
          Use an AI you already have to summarize, draft and find mail. Sift sends it only what you ask about,
          straight from this computer.{' '}
          <button className="sift-link" onClick={() => openUrl(HOW_IT_WORKS)}>
            How it works
          </button>
        </p>
      )}
      {notice && !error && <p role="status">{notice}</p>}
      {error && <p role="alert">{error}</p>}

      <section>
        <div>
          <h3>ChatGPT</h3>
          <p>
            {connecting === 'chatgpt'
              ? 'Finish signing in in your browser.'
              : 'Uses your ChatGPT plan, with its limits.'}
          </p>
          {status.chatgptAccounts.length > 0 && !busy && (
            <p>
              Continues as {status.chatgptAccounts[0]}.
              {status.chatgptAccounts.slice(1).map((email) => (
                <Fragment key={email}>
                  {' '}
                  <button
                    className="sift-link"
                    onClick={() => void connect({ provider: 'chatgpt', account: { known: email } })}
                  >
                    Use {email}
                  </button>
                </Fragment>
              ))}{' '}
              <button
                className="sift-link"
                onClick={() => void connect({ provider: 'chatgpt', account: 'new' })}
              >
                Use another account
              </button>
            </p>
          )}
        </div>
        {connecting === 'chatgpt' ? (
          <Button onClick={cancel}>Cancel</Button>
        ) : (
          <button
            className="sift-chatgpt-btn"
            disabled={busy}
            onClick={() => void connect({ provider: 'chatgpt' })}
          >
            <ChatGptMark /> Continue with ChatGPT
          </button>
        )}
      </section>

      {status.hasCodex && (
        <section>
          <div>
            <h3>Codex</h3>
            <p>Uses your ChatGPT plan through Codex on this computer. No new sign-in.</p>
          </div>
          <Button disabled={busy} onClick={() => void connect({ provider: 'codex' })}>
            {connecting === 'codex' ? 'Checking…' : 'Connect'}
          </Button>
        </section>
      )}

      <section>
        <div>
          <h3>Claude</h3>
          <p>
            {status.hasClaudeCode
              ? 'Uses your Claude plan through Claude Code on this computer.'
              : 'Uses your Claude plan through Claude Code, which isn’t installed yet.'}
          </p>
        </div>
        {status.hasClaudeCode ? (
          <Button disabled={busy} onClick={() => void connect({ provider: 'claude_code' })}>
            {connecting === 'claude_code' ? 'Checking…' : 'Connect'}
          </Button>
        ) : (
          <Button onClick={() => openUrl(CLAUDE_CODE)}>Get Claude Code</Button>
        )}
      </section>

      {status.hasOpencode && (
        <section>
          <div>
            <h3>OpenCode</h3>
            <p>
              Uses the AI you connected to OpenCode on this computer, such as Claude, Copilot or OpenRouter.
            </p>
          </div>
          <Button disabled={busy} onClick={() => void connect({ provider: 'opencode' })}>
            {connecting === 'opencode' ? 'Checking…' : 'Connect'}
          </Button>
        </section>
      )}

      <section>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void connect({ provider: keyFor, apiKey: key });
          }}
        >
          <h3>API key</h3>
          <p>
            Billed by use.{' '}
            <button type="button" className="sift-link" onClick={() => openUrl(keySource.url)}>
              Get a key from {keySource.label}
            </button>
          </p>
          <div>
            <select
              className="sift-select"
              aria-label="Company"
              value={keyFor}
              onChange={(e) => setKeyFor(e.target.value as typeof keyFor)}
            >
              {KEYS.map((k) => (
                <option key={k.value} value={k.value}>
                  {k.label}
                </option>
              ))}
            </select>
            <input
              className="sift-field"
              type="password"
              autoComplete="off"
              spellCheck={false}
              aria-label="API key"
              placeholder="Paste your key"
              value={key}
              onChange={(e) => setKey(e.target.value)}
            />
            <Button type="submit" disabled={busy || !key.trim()}>
              {connecting === keyFor ? 'Checking…' : 'Connect'}
            </Button>
          </div>
        </form>
      </section>

      <section>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void connect({ provider: 'local', baseUrl: address });
          }}
        >
          <h3>Local model</h3>
          <p>
            Ollama, LM Studio or another program. With a model on this computer, your mail never leaves it.
          </p>
          <div>
            <input
              className="sift-field"
              aria-label="Address of the local model"
              spellCheck={false}
              value={address}
              onChange={(e) => setAddress(e.target.value)}
            />
            <Button type="submit" disabled={busy || !address.trim()}>
              {connecting === 'local' ? 'Checking…' : 'Connect'}
            </Button>
          </div>
        </form>
      </section>
    </>
  );
}

const HOW: Record<NonNullable<AiStatus['provider']>, string> = {
  chatgpt: 'Using ChatGPT plan',
  claude_code: 'Using Claude Code',
  codex: 'Using Codex',
  opencode: 'Using OpenCode',
  anthropic: 'Using your Anthropic API key',
  openai: 'Using your OpenAI API key',
  gemini: 'Using your Gemini API key',
  local: 'Using your own model server',
};

const SIGN_OUT_NOTE =
  'You’re signed out here, but ChatGPT didn’t confirm it. To be sure, remove Sift under Settings in ChatGPT.';

function OnOff({
  title,
  text,
  on,
  onChange,
}: {
  title: string;
  text: string;
  on: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <div className="sift-setting">
      <span className="sift-ai-style">
        {title}
        <small>{text}</small>
      </span>
      <Switch checked={on} ariaLabel={title} onChange={onChange} />
    </div>
  );
}

function Connected({ status }: { status: AiStatus }) {
  const provider = status.provider!;
  const accounts = useAccounts((s) => s.accounts);
  const [models, setModels] = useState<AiModel[]>([]);
  const [style, setStyle] = useState(status.style);
  const [note, setNote] = useState<string | null>(null);
  const { apply } = useAi.getState();
  const describe = useAiRun();
  const [replaced, setReplaced] = useState<string | null>(null);

  const describeStyle = async () => {
    const accountIds = accounts.filter((a) => !status.excludedAccounts.includes(a.id)).map((a) => a.id);
    const before = style;
    const output = await describe.start({ kind: 'style', accountIds }, setStyle);
    if (!output) return setStyle(before);
    setStyle(output.text);
    setReplaced(before);
    void update({ style: output.text });
  };

  useEffect(() => {
    let live = true;
    ai.models()
      .then((list) => live && setModels(list))
      .catch((e) => live && setNote(readSiftError(e).message));
    return () => {
      live = false;
    };
  }, [provider]);

  const update = async (change: Parameters<typeof ai.update>[0]) => {
    try {
      apply(await ai.update(change));
    } catch (e) {
      setNote(readSiftError(e).message);
    }
  };
  const disconnect = async () => {
    try {
      const { status: next, confirmed } = await ai.disconnect();
      apply(next, confirmed ? null : SIGN_OUT_NOTE);
    } catch (e) {
      setNote(readSiftError(e).message);
    }
  };
  // A model that is no longer offered still shows as the current choice.
  const options = models.some((m) => m.id === status.model)
    ? models
    : [{ id: status.model, name: status.model }, ...models];

  return (
    <>
      <section>
        <div>
          <h3>{aiName(provider) === 'your local model' ? 'Local model' : aiName(provider)}</h3>
          <p>
            {provider === 'local' && status.onThisComputer ? 'Using a model on this computer' : HOW[provider]}
            {(status.account || status.baseUrl) && `: ${status.account || status.baseUrl}`}
          </p>
          {(provider === 'chatgpt' || provider === 'codex') && (
            <button className="sift-link" onClick={() => openUrl(CHATGPT_USAGE)}>
              Manage usage
            </button>
          )}
        </div>
        <Button onClick={() => void disconnect()}>Disconnect</Button>
      </section>
      {note && <p role="alert">{note}</p>}

      <label className="sift-setting">
        <span>Model</span>
        <select
          className="sift-select"
          value={status.model}
          onChange={(e) => void update({ model: e.target.value })}
        >
          {options.map((m) => (
            <option key={m.id} value={m.id}>
              {m.name}
            </option>
          ))}
        </select>
      </label>

      <PrepareSettings status={status} />
      <OnOff
        title="Finish my sentences"
        text="Sends what you’re writing and the messages before it when you pause. Tab takes the words on offer."
        on={status.complete}
        onChange={(complete) => void update({ complete })}
      />
      <OnOff
        title="Follow up for me"
        text="Reads your own mail that nobody answered for three days and writes a nudge. It counts towards the same daily limit."
        on={status.followUps}
        onChange={(followUps) => void update({ followUps })}
      />
      <OnOff
        title="Remember what I said I would do"
        text="Reads your newest message in each conversation. What you promised is in For you until it’s done. It counts towards the same daily limit."
        on={status.promises}
        onChange={(promises) => void update({ promises })}
      />

      <label className="sift-ai-style">
        How you write
        <small>Used for drafts, next to your earlier mail to the same person.</small>
        <textarea
          className="sift-field"
          rows={5}
          maxLength={1000}
          value={style}
          onChange={(e) => setStyle(e.target.value)}
          onBlur={() => style !== status.style && void update({ style })}
          placeholder="Short and direct. I start with “Hey” and end with just my name."
          readOnly={describe.state === 'running'}
        />
      </label>
      <div className="sift-ai-describe">
        {describe.state === 'running' ? (
          <span className="sift-ai-wait" role="status">
            <Spinner size={12} /> Reading mail you sent…
          </span>
        ) : (
          <Button size="sm" onClick={() => void describeStyle()}>
            Describe it from my sent mail
          </Button>
        )}
        {replaced !== null && describe.state === 'done' && (
          <button
            className="sift-link"
            onClick={() => {
              setStyle(replaced);
              void update({ style: replaced });
              setReplaced(null);
              describe.reset();
            }}
          >
            Undo
          </button>
        )}
        {describe.error && <AiError error={describe.error} onRetry={() => void describeStyle()} />}
      </div>

      <OnOff
        title="Learn from what I change"
        text="When you change a text before sending it, both are compared after a few times."
        on={status.learn}
        onChange={(learn) => void update({ learn })}
      />
      <Lessons learning={status.learn} />

      <p>
        {status.prepareInbox || status.complete || status.followUps || status.promises || status.learn
          ? 'Other than for what is on above, nothing'
          : 'Nothing'}{' '}
        goes to {aiName(provider)} until you ask for something, and no mail is ever sent without your yes.{' '}
        <button className="sift-link" onClick={() => openUrl(HOW_IT_WORKS)}>
          What is sent
        </button>
      </p>
    </>
  );
}
