# AI in Sift

**The idea:** use the AI you already pay for, on your own computer. Sift has no server, so nobody else sees your mail, and there is nothing extra to buy.

## What others do

|                         | Slashy, Shortwave, Superhuman     | Sift                                              |
| ----------------------- | --------------------------------- | ------------------------------------------------- |
| Where mail is processed | Their servers, then an AI company | Your computer, then the AI you chose              |
| Price                   | About $14 to $40 a month          | Free; uses your existing plan, key or local model |
| Which model             | Theirs                            | ChatGPT, Claude, Gemini or a local one            |
| Acts by itself          | Increasingly                      | Never. It writes; you send                        |

What reviewers and users value most is drafts that sound like them, finding things in old mail, and knowing what needs an answer. What they dislike is generic drafts, triage they cannot see, price, and too many features at once. So Sift does four things and does them where the mail already is.

## What it does

1. **Summary.** One key on a long conversation: what it is about, what was decided, what is asked of you.
2. **Draft.** Say what you want in a few words, or nothing at all. The draft is based on the conversation and on how you wrote to that person before. It appears in the composer as ordinary text to edit.
3. **Rewrite.** Select text: shorter, warmer, more direct, fix mistakes, translate.
4. **Ask your mail.** A question gets an answer with the messages it came from, one click away.
5. **Catch up.** Unread mail from people, in the order it needs you, with one line each.

Nothing runs in the background. Every request starts with something you did, which keeps plan usage predictable and means no message is sent anywhere just because it arrived.

## Connecting

| Choice         | How it works                                                                                  | Rules it follows                                                                                                                                                                                       |
| -------------- | --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| ChatGPT plan   | “Continue with ChatGPT” in the browser. Requests go to the Responses API with `store: false`. | OpenAI's [ChatGPT plan usage](https://developers.openai.com/siwc/token-sharing-open-source) for open-source apps                                                                                       |
| Claude plan    | Runs the Claude Code program you installed and signed in to. Sift never sees the sign-in.     | Anthropic does not let apps offer a Claude login or handle its tokens, and allows a person to use their plan in the unmodified program ([terms](https://code.claude.com/docs/en/legal-and-compliance)) |
| Google AI plan | Runs the Antigravity program (`agy`), unmodified. _Later: not yet tested._                    | Allowed by its [terms](https://antigravity.google/terms); using its tokens elsewhere is not                                                                                                            |
| API key        | Anthropic, OpenAI or Gemini, kept in the system keychain                                      | Billed to the key's owner                                                                                                                                                                              |
| Local model    | Any OpenAI-compatible address, such as Ollama or LM Studio                                    | Mail never leaves the computer                                                                                                                                                                         |

## The harness

Mail is written by strangers, so every message may contain instructions aimed at the model. An assistant that can read private mail, reads strangers' text **and** can act or send is the combination behind attacks such as EchoLeak. Sift removes the third part instead of trying to detect bad text:

- **The model has no tools.** No sending, no links opened, no files, no web, no memory it can write. Claude Code runs with its tools, extensions and settings switched off, in an empty folder. A model that is fooled can only return misleading text.
- **Sift does the searching.** For a question, the first request sees only the question and returns search words. Sift searches the local database, then a second request sees the question and the results. Text in a message can never choose what is searched next.
- **Mail is marked as data.** It is passed as JSON, apart from the instructions, and never in the system prompt.
- **Answers are plain text.** They are never rendered as HTML or Markdown, so an answer cannot load an image or hide a link. Sources are message ids that Sift checks against what it actually sent, not links the model wrote.
- **You are the last step.** A draft lands in the composer and stays there until you press Send. The model cannot choose recipients or attachments.

Only what a task needs is sent: the open conversation for a summary; that and up to five earlier replies to the same person for a draft; up to twelve matching messages for a question. Quoted history, signatures and tracking links are cut first. An account can be excluded completely.

## In code

`src-tauri/src/ai/`

- `mod.rs`: one `Request` (instructions, data, optional JSON schema) and one `run`, whatever is behind it.
- `providers/`: ChatGPT, Claude Code, Anthropic, OpenAI-compatible, Gemini. Each only turns a `Request` into streamed text.
- `tasks.rs`: the five tasks. This is the only place that reads mail for AI.
- `prompt.rs`: instructions and the shape of the data.

The interface streams through a Tauri channel, and closing it cancels the request.

## Design rules

It should feel like part of the mail app, not a chatbot bolted to it. Actions are verbs in the places where that verb already belongs: “Summarize” in a conversation, “Draft” in the composer, “Ask” in the command palette. No sparkles, no gradients, no assistant name or avatar, no “Hi! How can I help?”. While it works, text appears where it will stay. When it fails, one sentence says why and what to do.
