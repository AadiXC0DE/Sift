import { useEffect, useState } from 'react';
import { EditorContent, useEditor } from '@tiptap/react';
import { Placeholder } from '@tiptap/extensions';
import StarterKit from '@tiptap/starter-kit';
import { Bold, Italic, Link2 } from 'lucide-react';
import { withShortcut } from '../../keymap/format';

/** A signature is text with links: what an editor for messages has less of. */
const EXTENSIONS = [
  StarterKit.configure({
    heading: false,
    codeBlock: false,
    horizontalRule: false,
    link: { openOnClick: false },
  }),
  Placeholder.configure({ placeholder: 'No signature' }),
];

export default function SignatureEditor({
  html,
  label,
  onChange,
}: {
  html: string;
  label: string;
  onChange: (html: string) => void;
}) {
  const [link, setLink] = useState<string | null>(null);
  const [, redraw] = useState(0);
  const editor = useEditor({
    extensions: EXTENSIONS,
    content: html,
    editorProps: { attributes: { 'aria-label': label, role: 'textbox', 'aria-multiline': 'true' } },
    onUpdate: ({ editor: e }) => onChange(e.isEmpty ? '' : e.getHTML()),
  });
  useEffect(() => {
    const now = () => redraw((n) => n + 1);
    editor?.on('transaction', now);
    return () => void editor?.off('transaction', now);
  }, [editor]);
  if (!editor) return <div className="sift-signature" />;

  const applyLink = () => {
    const href = link?.trim();
    const chain = editor.chain().focus().extendMarkRange('link');
    if (!href) chain.unsetLink().run();
    else {
      const url = /^[a-z]+:/i.test(href) ? href : href.includes('@') ? `mailto:${href}` : `https://${href}`;
      if (editor.state.selection.empty && !editor.isActive('link')) {
        chain
          .insertContent({ type: 'text', text: href, marks: [{ type: 'link', attrs: { href: url } }] })
          .run();
      } else chain.setLink({ href: url }).run();
    }
    setLink(null);
  };
  const tool = (name: string, key: string, active: boolean, icon: React.ReactNode, act: () => void) => (
    <button
      type="button"
      className="sift-tool"
      aria-label={name}
      aria-pressed={active}
      title={key ? withShortcut(name, key) : name}
      onMouseDown={(e) => e.preventDefault()}
      onClick={act}
    >
      {icon}
    </button>
  );
  return (
    <div className="sift-signature">
      <EditorContent editor={editor} />
      <div role="toolbar" aria-label="Formatting of the signature">
        {tool('Bold', '⌘B', editor.isActive('bold'), <Bold size={14} />, () =>
          editor.chain().focus().toggleBold().run(),
        )}
        {tool('Italic', '⌘I', editor.isActive('italic'), <Italic size={14} />, () =>
          editor.chain().focus().toggleItalic().run(),
        )}
        {tool('Link', '', editor.isActive('link'), <Link2 size={14} />, () =>
          setLink(link === null ? ((editor.getAttributes('link').href as string) ?? '') : null),
        )}
        {link !== null && (
          <input
            autoFocus
            aria-label="Link address"
            placeholder="company.example"
            value={link}
            onChange={(e) => setLink(e.target.value)}
            onKeyDown={(e) => {
              if (e.key !== 'Enter' && e.key !== 'Escape') return;
              e.preventDefault();
              e.stopPropagation();
              if (e.key === 'Enter') applyLink();
              else {
                setLink(null);
                editor.commands.focus();
              }
            }}
          />
        )}
      </div>
    </div>
  );
}
