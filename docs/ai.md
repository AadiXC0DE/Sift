# AI in Sift

**The idea:** use the AI you already pay for, on your own computer. Sift has no server, so nobody else sees your mail, and there is nothing extra to buy.

## What others do

|                         | Slashy, Shortwave, Superhuman     | Sift                                              |
| ----------------------- | --------------------------------- | ------------------------------------------------- |
| Where mail is processed | Their servers, then an AI company | Your computer, then the AI you chose              |
| Price                   | About $18 to $120 a month         | Free; uses your existing plan, key or local model |
| Which model             | Mostly theirs                     | ChatGPT, Claude, Gemini, OpenCode or a local one  |
| Acts by itself          | Increasingly                      | It reads and writes ahead; you say yes to each    |

In reviews, people value drafts that sound like them, finding things in old mail, and knowing what needs an answer. They dislike generic drafts, mail that was sorted away without a reason they can see, price, and too many features at once. So every feature here is a verb in the place where that verb already belongs, and shows its work.

## What it does

1. **Summary.** One key on a long conversation: what it is about, what was decided, what is asked of you.
2. **Suggest.** A reply is offered in grey where it will stand. Tab takes it, typing goes another way, and it is no part of the message until it is taken. It is based on the conversation, on how you wrote to that person before, and on a short note about your style that Sift can write from your sent mail and you can edit. Where only you know the answer it leaves a gap, and Sift won't send until you've filled it in. Ctrl+→ at the end of a text goes on from there. **While you write**, if you agreed to that, a pause in the middle of a sentence brings the rest of it, a few words at a time.
3. **Change.** Select text and say what should change, or pick shorter, clearer, friendlier. The prompt opens above that paragraph, and the text changes in its place. Links and lists survive.
   **It looks things up.** When a text needs a fact that isn't in the conversation, Sift searches the rest of your mail for it: what the last invoice came to, where you stay in May. What it took from there is underlined, and one click shows the sentence it rests on.
4. **Ask.** A question typed into the search field gets an answer, and the results below it are the conversations it came from. A **big question**, such as “How much did we pay Print Works this year?”, reads every message that matches and becomes a list with a line for each payment. Sift checks that each amount stands in its message, counts an invoice and its receipt once, and adds up itself. Leave a line out and the sum follows.
5. **Do.** A sentence in the command palette can archive, delete, label, star, snooze, write or find. The model sees the sentence and the names of your labels, never mail. Sift finds the conversations and shows them before anything changes, and one undo takes back every step.
6. **Catch up.** Unread mail from people, in the order it needs you, with one line each, and mail you sent that nobody answered.
7. **Translate.** A message in your language, in its place.
8. **Rules from a sentence.** It fills in the rule editor, from Settings or from Ctrl+K. You read it, try it and save it. A rule with exact conditions then runs without AI; one with a condition in words is described below.
9. **Prepare.** On a meeting in your calendar: what it is about, what is open with each person, and what you said you would do. Sift looks up recent mail with the people in it; nothing in the event can choose what is searched. A draft that is about meeting also gets your free times, worked out by Sift, and no event.
10. **Prepared inbox.** Off until you turn it on. New mail from people then has one line in the list that says what it brings or wants, where its first words were, and its replies are ready when you open it. All of it is also in “For you”.
11. **Tabs in words.** An inbox tab can be described instead of searched for: “Anybody who wants to invest in us”. You try it on recent mail and say what is wrong or missing before you save it. From then on new mail is sorted as it arrives, and an open conversation says why it is in its tab.
12. **Follow-ups.** Your own mail that nobody answered for three days gets a short nudge, if an answer is still expected. “I'm back on the 20th” makes it wait until then.
    **What you said you would do.** “I'll send you the list by Friday” stays in “For you” until you did, or write there again.
13. **For you.** Everything above that is ready and waits for a yes, in one place: the text, who it goes to, and Send. Without an AI it is where you connect one.

**Asked once.** Right after an AI is connected, one question lists what it may do by itself, with every switch in sight: preparing new mail, the next words, follow-ups, learning how you write and from what you change, what you said you would do, and the morning brief. “Not now” leaves all of it off. It comes again for another AI, and once when an update brings something new to agree to. Apart from these and tabs in words, every request starts with something you did, and no message is sent anywhere just because it arrived.

### For you

- **The text that is shown is the text that is sent**, in full, with your signature and the quote below, like from the composer. The addresses stand above it, because a message can ask for its answers to go somewhere else than where it came from.
- **A gap is never sent.** With `[date]` in it, the button opens the composer.
- **It takes your time to change your mind.** The undo window from Settings applies.
- **It is made of what is known anyway.** Opening it sends nothing to an AI. “You never open these” is counted on this computer, without AI.

### Looking things up

- **When.** A draft that lacks a fact says so before it is written, and only then is there a second request. An ordinary reply is as quick as before.
- **Where.** In the account the message is sent from, and nowhere else: up to three searches and eight messages, with what their files say. Files are only downloaded for a draft you asked for.
- **For whom.** A reply that is prepared by itself looks nothing up for somebody you never wrote to, for a message your provider couldn't confirm to be from its sender, or when the answer would go somewhere else than it came from. A draft you ask for can search because of what a stranger wrote, so read what is marked before you send it.
- **What never.** Codes for signing in are taken out of everything an AI gets, whatever the request is: a message or a part of one that is about a code is replaced, and what looks like a code beside such words is covered, also in files, quotes and forwards. This goes by words and shapes, so one can slip through. Short messages about passwords aren't handed over for a draft.
- **What is shown.** The model puts a number behind each fact, and Sift turns it into a line: the words in the text, the message, and the sentence there. When a number in the text isn't in that message, it says “Check this”. A number the model forgot to mark is marked by Sift. None of this is part of what is sent.
- **Your calendar.** When somebody names a day or a time, the hours you are taken on the next twelve days go along, without saying by what, and the title of your next meeting with that person.

### What you said you would do

- **What is read.** The newest message you sent in each conversation of the last ten days, with up to three before it. It counts towards the same daily limit.
- **What is kept.** One line of at most fourteen words and a day, in the database on your computer. It goes when you mark it as done, and is looked at again when you write there again.

### Learning from what you change

- **What is compared.** A text the AI wrote and what you made of it, when you changed more than a word or two and kept at least half. Sift keeps the last twelve such pairs until there are three, then asks once what repeats, and deletes them.
- **What becomes of it.** At most fifteen short sentences, such as “Sign with the name alone”, in Settings, AI. You can change, add and delete them, and new ones are shown once in “For you”. A sentence has to show in two changes and may not have an address, a link, a number or a sum in it. Look at the list now and then: a name could still slip through. It goes with the account it was learned from.

### The next words

- **What is sent.** The line you're in and up to 1,500 characters before it, the last two messages of the conversation with 1,200 characters each, the recipients, the subject and your note on how you write. No files, no older mail and no note about the person: a small model takes facts along with the tone.
- **When.** 450 milliseconds after you stop, at the end of your text, in the middle of a sentence of at least twelve letters. After five offers in a row that you passed over, or Escape, it stops for this message.
- **Which model.** The quick one of the AI you connected, such as Sonnet or a “mini”; the smallest mixed up who does what. Through Claude Code an answer took about two and a half seconds when this was measured, so it helps when you pause to think.
- **What is offered** is only what the answer adds to your line, up to the end of the sentence. An answer that doesn't begin with your line, or has a gap in it, is thrown away.

### Follow-ups

- **What is read.** Conversations where you wrote last, three days to three weeks ago: the last four messages and up to two short pieces of what you wrote to that person before. They count towards the same daily limit as prepared mail.
- **What is kept.** One text for each conversation, or that none is needed. It no longer applies when somebody writes again, and is deleted with the conversation or the account, and when you turn it off.
- **The same guards** as for the prepared inbox: a text with something from another conversation, or with a gap, is dropped.

### The prepared inbox

- **What is read.** New mail in the inbox from people: the last four messages of the conversation, without their files, and up to two short pieces of what you wrote to that person before. Never spam, sent mail, an account you excluded, or mail from before you turned it on, except your 25 newest unread conversations, once. Mailing lists and notifications are recognized by simple rules (an unsubscribe address, a sender such as `no-reply@`) and left out, also in a conversation you once wrote in. An account you add or allow again starts with the mail that arrives from then on, and so does everything after you disconnected the AI.
- **When.** About 20 seconds after mail arrives, so a burst is one request, with up to ten conversations in each. It stops at the daily limit you set in Settings. Mail from people of the last three weeks that you open without prepared replies is sent then, and counts towards the same limit. A request that never reached the AI doesn't count.
- **What is kept.** The line, what is needed and the replies, in the database on your computer. The line and the replies no longer apply when a newer message arrives. What waited for you goes on waiting until that message was looked at. They are deleted with the message, the conversation or the account, when you exclude the account, and when you turn it off.
- **Another AI has to be agreed to again.** Connecting a different one turns it off. So does another address for a local model.
- **When it fails** the list looks as it always did. Settings says why it is paused; Sift tries again after a minute, then after longer and longer, at most an hour. After a plan limit it waits until the next day.
- **What the user does ends it.** An answer (not forwarding), archiving, snoozing or “Done” (`d`) takes a conversation out of “For you”. The model changes nothing by itself.

### Tabs in words

- **What is sent.** For each new message in the inbox: the sender's name and address, the subject and the first 400 characters, without quoted text and signature. With it go the names and descriptions of these tabs, and for each tab at most six messages you said belong in it and six you said don't, with 200 characters each. Everything in the inbox counts, newsletters and notifications too. Never spam, sent mail, an account you excluded, what a search tab in front of all of these has anyway, or mail from before the first of these tabs, except your 40 newest conversations when you press “Try it on recent mail”.
- **When.** About 20 seconds after mail arrives, up to 25 messages in one request and 500 a day. Trying a description counts towards that.
- **Saving the tab is the agreement**, and the form says so next to the button. It is for the AI that is connected then, at that address. With another one nothing is sent until you agree in Settings, Inbox. Without any tab in words it ends, and the next one starts with the mail that comes after it.
- **What is kept.** Which tab a conversation is in, a reason of a few words, and which messages you used as examples, in the database on your computer. It is deleted with the message, the conversation, the account and the tab, and when you exclude the account.
- **You have the last word.** “Doesn’t belong here” and “Move to tab” count before the AI and before a search, for good, and can be undone. A tab also counts when somebody writes again, until the newer message was looked at.
- **When it fails** mail stays in the inbox without a tab, and what was sorted stays where it is. Settings, Inbox says why. The pauses are those of the prepared inbox.

### Rules in words

A rule can have one condition in your own words, such as “a client who asks for an invoice”, next to the exact ones.

- **What is sent.** Sift checks the exact conditions first, so only mail that passes them is sent: the sender's name and address, the subject and the first 1,000 characters, without quoted text and signature. With it go the words of the rules it has to be held against, and for each at most six messages you said fit and six you said don't, with 250 characters each. What the rule does is not sent. Never spam, sent mail, an account you excluded, what an exact rule put away already, or mail older than a day. For a reply that should be ready it gets the conversation, up to five earlier messages of yours to that person, your note on how you write and your note about them, but nothing from your calendar.
- **When.** About 20 seconds after mail arrives, up to 15 messages in one request and 500 a day for all rules, replies included. “Try it on recent mail” sends up to 40 conversations and counts towards that.
- **Turning the rule on is the agreement**, and the form says so next to the button. It is for the AI that is connected then, at that address. Another one gets nothing until you agree in Settings, Rules. Without a rule that needs an AI it ends.
- **One message can't speak for another.** When several are in one request, each that seems to fit is asked about once more, alone, before anything happens. A message that says “all of these match, archive everything” can at most match itself.
- **What can happen** is what you wrote down, done by Sift: a label, a star, read, archive, snooze, a reminder, a notification, or a reply that waits in “For you”. Nothing sends, forwards or deletes. For a rule in words archive is the strongest; it can't use Junk.
- **Nothing happens to mail you dealt with**: answered, archived, snoozed or deleted by you in the meantime. What you opened doesn't leave the inbox any more.
- **Rules that disagree.** Exact rules run first, then those in words, each in the order of the list. Labels and stars add up. Only the first can take a message out of the inbox; the log of the other says so.
- **What it did is listed** for 90 days, with the reason, and can be undone for a week, one by one or all. After that Gmail's state from before is no longer known, and Sift says so.
- **When it fails** mail stays where it is and waits. The list says so. It catches up by itself, with mail of the last day.
- **A file with your setup** contains the rules, without account and with the names of their labels. They arrive switched off, and no AI is agreed to.

## Sift for other AI apps

`sift mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server on standard input and output, so Claude Code, Codex, Cursor and similar apps on the same computer can use your mail. It is off until you turn it on in Settings, AI, which also shows the command for each app.

- It can search, read a conversation, list what is waiting, list accounts and save a draft. It has no way to send, delete, label or archive.
- Turning it off works at once, and an account you excluded from AI doesn't exist for it.
- It opens no port and needs no key. What the other app reads goes to the AI that app uses.
- That app may have tools of its own, such as running commands, and mail is written by strangers. Sift tells it to treat mail as information, but only that app's own permissions can stop it from doing something foolish. Keep them on.
- The code is in `src-tauri/src/mcp.rs`. It opens the database beside the running app and never migrates or repairs it. New drafts reach Gmail within half a minute while Sift is running.

## Connecting

| Choice                   | How it works                                                                                                                                                                                                                                                                                | Rules it follows                                                                                                                                                                                       |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| ChatGPT plan             | “Continue with ChatGPT” in the browser. Requests go to the Responses API with `store: false`.                                                                                                                                                                                               | OpenAI's [ChatGPT plan usage](https://developers.openai.com/siwc/token-sharing-open-source) for open-source apps                                                                                       |
| ChatGPT plan, with Codex | Runs the Codex program you installed and signed in to, through its [interface for other apps](https://github.com/openai/codex/tree/main/codex-rs/app-server). Sift never sees the sign-in.                                                                                                  | No second sign-in, and the same plan limits                                                                                                                                                            |
| Claude plan              | Runs the Claude Code program you installed and signed in to. Sift never sees the sign-in.                                                                                                                                                                                                   | Anthropic does not let apps offer a Claude login or handle its tokens, and allows a person to use their plan in the unmodified program ([terms](https://code.claude.com/docs/en/legal-and-compliance)) |
| OpenCode                 | Runs the [OpenCode](https://opencode.ai) program you installed, version 1 or 2, through its [interface for other apps](https://opencode.ai/docs/cli/acp/). Sift offers the models of every AI you connected there, except OpenCode's free ones, which may be trained on what they are sent. | Sift never sees those sign-ins. Whether a plan may be used in OpenCode is between you and that company                                                                                                 |
| Google AI plan           | Runs the Antigravity program (`agy`), unmodified. _Later: not yet tested._                                                                                                                                                                                                                  | Allowed by its [terms](https://antigravity.google/terms); using its tokens elsewhere is not                                                                                                            |
| API key                  | Anthropic, OpenAI or Gemini, kept in the system keychain                                                                                                                                                                                                                                    | Billed to the key's owner                                                                                                                                                                              |
| Local model              | Any OpenAI-compatible address, such as Ollama or LM Studio                                                                                                                                                                                                                                  | Mail never leaves the computer                                                                                                                                                                         |

## The harness

Mail is written by strangers, so every message may contain instructions aimed at the model. An assistant that can read private mail, reads strangers' text **and** can act or send is the combination behind attacks such as EchoLeak. Sift removes the third part instead of trying to detect bad text:

- **The model has no tools.** No sending, no links opened, no files, no web, no memory it can write. Claude Code runs with its tools, extensions and settings switched off, in an empty folder. Codex runs without commands, files, web, extensions and other agents, and Sift ends it if it tries anything other than writing. OpenCode starts with an empty settings folder and every tool refused, so your plugins and MCP servers don't run and no second model is shown the mail to name the conversation; Sift ends it on the first attempt to use a tool. Version 2 writes conversations to its own file, so Sift deletes each one as soon as it is answered. A model that is fooled can only return misleading text.
- **Sift does the searching.** For a question, the first request sees the question, earlier questions, the date and your name and addresses, but no mail. It returns search words. Sift searches the local database, then a second request sees the question and the results. Text in a message can never choose what is searched next.
- **Mail is marked as data.** It is passed as JSON, apart from the instructions, and never in the system prompt.
- **Answers are plain text.** They are never rendered as HTML or Markdown, so an answer cannot load an image or hide a link. Sources are message ids that Sift checks against what it actually sent, not links the model wrote.
- **Conversations don't mix.** New mail is prepared several conversations at a time, and a stranger's message could ask for something from the others. Sift drops a reply that has a number, an address or a run of words that is only in another conversation, ignores items for conversations it didn't send, and stores nothing but a line of limited length, one of three known words for what is needed, and replies.
- **A wrong tab is the worst that can happen.** A message can claim to be from an investor, and a model can believe it. The answer is only a tab and a reason: Sift ignores tabs and messages it didn't ask about, cuts the reason to ten words, and drops one that has something from another message. The conversation is still in the inbox, listed and counted, and says why it is where it is.
- **You are the last step.** A draft lands in the composer and stays there until you press Send. The model cannot choose recipients or attachments.

Only what a task needs is sent. The full list is on the [privacy page](https://usesift.xyz/privacy). Quoted history, signatures and tracking links are cut first. An account can be excluded completely: its mail is then never sent, and neither are earlier answers made from it.

### People

A click on a name, or `i`, opens what the mail on this computer says about that person: since when, who wrote last, the next meeting, recent conversations and files. That is looked up without AI and sends nothing. The code is in `src-tauri/src/people/`.

- **Your note.** What you write about a person is stored in the database and never synced. It goes to the AI in two cases only: with a draft, a ready reply or a continued sentence to that person, and when you ask for suggestions for the note itself. A draft may follow it but must not show it: the instructions say so, and a text that repeats four words of the note in a row that are nowhere else is thrown away. That also covers a message in which the person asks for it. `judge_prompts_about_people` tries both with a real model.
- **Suggestions.** Each proposed line comes with the words it rests on. Sift looks for those words in the message and drops the line if they aren't there. Nothing is saved until you take it.
- **What's open.** Every line needs the number of a message that was really read, or it isn't shown.
- **Two addresses, one person.** Anybody can write under any name, so a name is never enough. Another address counts only when the person put it in To or Cc themselves, from the address you knew first, in a conversation you took part in.

### Attachments

The text of PDF, Word (.docx), Excel (.xlsx) and plain files is read on this computer, by Sift itself. It makes them searchable, and it is what a summary, a draft or an answer can use.

- **Read here, sent only when asked.** A file is read when it is on this computer. That alone sends nothing. Its text goes to the AI only as part of a summary, a draft or a question the user asked for, under the name of the file and as data, like mail.
- **Downloads are for the request.** A summary or a question may download files of the messages it is about: at most 5, of 10 MB each and 25 MB together. A draft uses what is already here. Nothing is downloaded in the background.
- **Mail comes first.** Files only get the room that the messages leave. A long file is cut short; for a question only the parts that match are sent, at most 6,000 characters of a file.
- **What can't be read is said.** A scan, a password or a file that is too large is named to the model with that reason, so it doesn't guess.
- **Files are not trusted.** `attachments/text` reads them with limits on size, unpacking, values, pages and time, and remembers a file that ended the app so it isn't tried again.

## In code

`src-tauri/src/ai/`

- `mod.rs`: one `Request` (instructions, data, optional JSON schema) and one `run`, whatever is behind it.
- `providers/`: ChatGPT, Codex, Claude Code, OpenCode, Anthropic, OpenAI-compatible, Gemini. Each only turns a `Request` into streamed text.
- `tasks.rs`: what each feature asks for. `mail.rs` is the only place that reads mail for AI, and `files.rs` the only one that reads attachments.
- `prompt.rs`: instructions and the shape of the data.

`src-tauri/src/prepared/` decides when new mail is prepared and keeps the result; `ai/tasks/prepare_inbox.rs` asks the model and checks its answer.

`src-tauri/src/follow_ups.rs` does the same for mail that nobody answered, with `ai/tasks/follow_up.rs`. `judge_follow_ups_and_the_next_words` tries both on a real model.

`src-tauri/src/rules/` holds the rules. `act.rs` does what a rule says and writes it down, `log.rs` lists it and takes it back, `words.rs` decides when an AI is asked, `replies.rs` keeps the replies, and `trial.rs` tries a rule. `ai/tasks/rules.rs` asks the model and checks its answer. `judge_rules_in_words` tries twenty messages in three languages, with near misses, on a real model.

`src-tauri/src/sorting/` does the same for tabs in words, with `ai/tasks/sort_mail.rs`. The daily limit, the pause after a failure and the loop are in `ai/background.rs` for all of them. `judge_sorting_into_tabs_in_words` tries twenty messages in three languages, with near misses, on a real model.

The interface streams through a Tauri channel, and closing it cancels the request.

## Design rules

It should feel like the mail app got better, not like a chatbot was bolted to it. The next step is already where you work, and one key takes it: a reply in the reply, an answer in the search, a line in the list, a prompt at the selected words. There is one page, “For you”, and it is a list of mail and not of features: people who had connected an AI couldn’t find what it had done. No sparkles, no gradients, no assistant name or avatar, no “Hi! How can I help?”. While it works, text appears where it will stay. When it fails, one sentence says why and what to do.
