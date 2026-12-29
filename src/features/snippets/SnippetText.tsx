import { expandSnippet, type SnippetContext } from './snippetsStore';

/** A snippet as it arrives in a message: names filled in, gaps marked. */
export function SnippetText({ text, context }: { text: string; context: SnippetContext }) {
  return text.split(/(\{\w+\}|\[[^\][\n]{1,60}\])/).map((part, i) => {
    // The odd ones are what was split at.
    if (i % 2 === 0) return part;
    if (part.startsWith('[')) {
      return (
        <span key={i} className="sift-snippet-gap">
          {part.slice(1, -1)}
        </span>
      );
    }
    const filled = expandSnippet(part, context);
    return (
      <span key={i} className={filled === part ? 'sift-snippet-gap' : 'sift-snippet-filled'}>
        {filled}
      </span>
    );
  });
}
