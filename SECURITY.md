# Security

Sift shows mail written by strangers and keeps your mail and sign-ins on your computer, so reports are taken seriously.

**Please don't open a public issue.** Use [Report a vulnerability](https://github.com/AadiXC0DE/Sift/security/advisories/new) on GitHub; only the maintainer can read it. You'll get an answer within a week. Say what you did, what happened, and which version and system you used. A made-up message that shows the problem helps most.

Fixes go into the newest version. Older ones get none.

## What counts

- A message that runs a script, reaches the app from its frame, or loads something from the internet without permission
- Mail that makes a connected AI, or an app that uses Sift's MCP server, do more than return text
- Mail or sign-ins that end up somewhere the [privacy page](https://usesift.xyz/privacy) doesn't name, such as a log
- Mail that is sent to the wrong person, or sent without the user pressing Send
- An update that is installed without a valid signature

## What Sift relies on

- Mail is shown in a sandboxed frame without access to the app, with its own content policy ([`MailFrame.tsx`](src/features/thread-view/MailFrame.tsx)).
- Sign-ins are in the system's keychain, never in the database.
- A model gets text and returns text, without tools ([docs/ai.md](docs/ai.md#the-harness)).
- Updates are signed, and the app checks the signature.

The database itself isn't encrypted. Whoever can read the files of your user account can read your mail, so turn on FileVault, BitLocker or LUKS.
