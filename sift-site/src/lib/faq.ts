/** Questions people ask about Sift, for the FAQ, the front page and search engines. */
export interface Question {
  q: string;
  a: string;
  /** Also on the front page. */
  home?: boolean;
}

export const faqs: Question[] = [
  {
    home: true,
    q: 'Which accounts work?',
    a: 'Gmail and Google Workspace. On Workspace, your administrator has to allow app passwords. Outlook, iCloud and other providers are not supported.',
  },
  {
    home: true,
    q: 'Why does Sift need an app password?',
    a: 'Google makes apps that read whole mailboxes pass a paid yearly audit before they can show a “Sign in with Google” button. An app password is Google’s own alternative: it works for one app, and you can revoke it at any time in your Google account.',
  },
  {
    q: 'Is it safe to open? My computer warns me.',
    a: 'The warning means Apple or Microsoft hasn’t registered the developer, not that something was found. Every release lists checksums so you can confirm your download, and the source is public.',
  },
  {
    q: 'Is Sift made by Google?',
    a: 'No. Sift is an independent open-source project. It works with Gmail through the same open mail protocols other mail apps use.',
  },
  {
    q: 'What works offline?',
    a: 'Reading and searching mail that has been downloaded, and writing. Archives, labels, replies and other changes wait in a queue and are sent when you’re back online.',
  },
  {
    home: true,
    q: 'Do snoozes and scheduled mail need Sift to be running?',
    a: 'Sift, yes; its window, no. There is no server to do it for you, so Sift goes on in the background when you close the window, and it can start with your computer. If the computer was off or asleep at that time, Sift catches up as soon as it’s back.',
  },
  {
    home: true,
    q: 'Does it use AI?',
    a: 'Only if you connect one. You can use your ChatGPT plan (also through Codex), your Claude plan through Claude Code, whatever you connected to OpenCode, an Anthropic, OpenAI or Gemini API key, or a model on your own computer. Then it suggests replies in your style, answers questions in search, does what you type into the command palette, and summarizes, translates and prepares you for meetings. Nothing is sent until you ask, with two exceptions that are off until you turn them on: preparing new mail from people as it arrives, and sorting new mail into tabs you described in words. You can keep an account out of all of it. People, notifications and newsletters are told apart by simple rules, not AI.',
  },
  {
    home: true,
    q: 'Can an email trick the AI into doing something?',
    a: 'It can’t do anything. The model only gets text and only returns text: it cannot send, delete, open links or read other mail. When you type what should happen, the model sees your sentence and no mail, and Sift shows you what will change first. A malicious message could still make a summary or a suggested reply misleading, so check what matters in the message itself.',
  },
  {
    q: 'Does AI cost extra?',
    a: 'Not from Sift. A ChatGPT or Claude plan is used within its own limits, an API key is billed by its owner, and a local model is free.',
  },
  {
    q: 'What happens with my mail in OpenCode?',
    a: 'Sift starts your OpenCode with every tool switched off, and without your plugins and MCP servers. It gets the text of one request and returns text. The conversation is deleted right after. OpenCode’s own free models are not offered, because they may be trained on what they are sent.',
  },
  {
    q: 'How do I take my settings to another computer?',
    a: 'In Settings, Advanced, export your setup: settings, themes, tabs, actions, shortcuts and snippets in one file you can read. It holds no mail, accounts or passwords. Import it on the other computer.',
  },
  {
    q: 'Which calendars work?',
    a: 'Any that gives you a private address: Google, Outlook, iCloud and most others. Sift reads it and never changes it. Answers to invitations go to the organizer by email, like from any mail app.',
  },
  {
    q: 'Can Claude Code or Codex use my mail through Sift?',
    a: 'Yes, if you turn it on in Settings, AI. They can then search your mail and save drafts on this computer. They can’t send, delete or change anything through Sift.',
  },
  {
    home: true,
    q: 'What does it cost?',
    a: 'Nothing. Sift is free and open source under the MIT license.',
  },
];
