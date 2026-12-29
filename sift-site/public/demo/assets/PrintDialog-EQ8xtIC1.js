import{An as e,L as t,Ra as n,Va as r,kn as i,ma as a,ta as o,x}from"./index.e2e-B6y1cxlD.js";import{t as c}from"./Switch-LkHhbbNh.js";var l=r(n(),1),u=[`.gmail_quote`,`.yahoo_quoted`,`[id^="divRplyFwdMsg"]`,`blockquote[type="cite"]`,`blockquote.cite`,`#divRplyFwdMsg`],d=`
html, body { margin: 0; padding: 0; background: #fff; color: #000; }
@page { margin: 16mm; }
table, thead, tbody, tfoot, tr, td, th, img { page-break-inside: avoid; break-inside: avoid; }
/* A printed <details> whose content is closed still prints the summary, so a
   collapsed quote is hidden outright instead of relying on the element. */
details.sift-quote[data-sift-quote="collapsed"] { display: none; }
`;function f(e){let{subject:n,from:r,to:i,date:o,html:c,text:l,includeQuoted:f,css:p,title:m}=e,h=e.cc??[],g=[[`From`,r],[`Date`,Number.isFinite(o)?a(new Date(o),`PPPp`):`Unknown date`],[`To`,i]];h.length&&g.push([`Cc`,h.join(`, `)]);let _=g.map(([e,t])=>`    <div class="sift-print-row"><span class="sift-print-label">${x(e)}</span><span class="sift-print-value">${x(t)}</span></div>`).join(`
`);return`<!doctype html>
<html>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${x(m??n)}</title>
<style>${p}${d}</style>
</head>
<body>
  <header class="sift-print-head">
    <h1 class="sift-print-subject">${x(n)}</h1>
${_}
  </header>
${function(e,n,r){if(e&&e.trim()){let n=new DOMParser().parseFromString(t(e.replace(/<script\b[^>]*>[\s\S]*?<\/script\s*>/gi,``).replace(/<script\b[\s\S]*$/i,``).replace(/<\/script\s*>/gi,``)),`text/html`);for(let e of Array.from(n.querySelectorAll(`script`)))e.remove();return function(e,t){let n=e.ownerDocument;for(let r of Array.from(e.querySelectorAll(u.join(`, `)))){if(r.closest(`details.sift-quote`))continue;let e=n.createElement(`details`);e.className=`sift-quote`,t?e.setAttribute(`open`,``):e.setAttribute(`data-sift-quote`,`collapsed`);let i=n.createElement(`summary`);i.textContent=`Show quoted text`,r.parentNode?.insertBefore(e,r),e.append(i,r)}}(n.body,r),`<div class="sift-print-body">${n.body.innerHTML}</div>`}return`<div class="sift-print-body"><pre class="sift-print-text">${x(n??``)}</pre></div>`}(c,l,f)}
</body>
</html>
`}var p=o(),m=1500,h=500,g=`data-sift-print`;function _(e){return e!==null&&typeof e.print==`function`}async function v(e){let t=document.createElement(`iframe`);t.setAttribute(g,``),t.setAttribute(`aria-hidden`,`true`),t.tabIndex=-1,t.style.position=`fixed`,t.style.left=`-10000px`,t.style.top=`0`,t.style.width=`1px`,t.style.height=`1px`,t.style.border=`0`,document.body.appendChild(t);try{if(!_(t.contentWindow))return`blocked`;let n=new Promise(e=>{let n=0,r=()=>{window.clearTimeout(n),t.removeEventListener(`load`,r),e()};n=window.setTimeout(r,m),t.addEventListener(`load`,r)});t.srcdoc=f(e),await n;let r=t.contentWindow;if(!_(r))return`blocked`;let i=r.document.fonts?.ready;return i&&await Promise.race([i.catch(()=>void 0),new Promise(e=>window.setTimeout(e,h))]),r.focus(),r.print(),`printed`}finally{t.remove()}}function y({open:t,onClose:n,subject:r,from:a,to:o,cc:x,date:u,html:d,text:f}){let[m,h]=l.useState(!1),[_,y]=l.useState(!1),[b,s]=l.useState(null);l.useEffect(()=>{t?(h(!1),y(!1),s(null)):function(){for(let e of Array.from(document.querySelectorAll(`iframe[${g}]`)))e.remove()}()},[t]);let S=async()=>{y(!0);try{if(await v({subject:r,from:a,to:o,cc:x,date:u,html:d,text:f,includeQuoted:m,css:`/*
 * Print stylesheet (P9.3).
 *
 * Embedded verbatim into the standalone document \`printDocument.ts\` builds, so
 * it must not reference the app's CSS custom properties: nothing but what this
 * file defines exists inside the print frame. The page-level rules (page
 * margins, page-break avoidance, hidden collapsed quotes) are added by the
 * builder, because they encode the "include quoted text" decision.
 */

html,
body {
  margin: 0;
  padding: 0;
}

body {
  font-family:
    -apple-system, BlinkMacSystemFont, 'SF Pro Text', system-ui, 'Segoe UI', Roboto, 'Adwaita Sans',
    Cantarell, Ubuntu, Helvetica, Arial, sans-serif;
  font-size: 11pt;
  line-height: 1.45;
  color: #000;
  background: #fff;
}

/* Header block: subject, then sender/date/recipients. */
.sift-print-head {
  margin: 0 0 12px;
  padding: 0 0 8px;
  border-bottom: 1px solid #999;
}

.sift-print-subject {
  margin: 0 0 6px;
  font-size: 14pt;
  font-weight: 600;
}

.sift-print-row {
  display: flex;
  gap: 8px;
  font-size: 9pt;
}

.sift-print-label {
  flex: 0 0 44px;
  color: #555;
}

.sift-print-value {
  flex: 1 1 auto;
  min-width: 0;
  color: #000;
  overflow-wrap: anywhere;
}

.sift-print-body {
  font-size: 11pt;
}

/* Keep images inside the page; authored inline styles still win. */
.sift-print-body img {
  max-width: 100%;
}

/* Structure in HTML mail is authored, so only the page unfriendly parts of a
   table are normalised here. */
.sift-print-body table {
  border-collapse: collapse;
}

/* Plain-text mail keeps authored whitespace (indentation, code, ASCII art). */
.sift-print-text {
  margin: 0;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 9.5pt;
  white-space: pre-wrap;
  overflow-wrap: break-word;
}

/* Collapsed quoted replies, matching the reader (MailFrame / shim). */
details.sift-quote {
  margin-top: 8px;
  color: #444;
}

details.sift-quote > summary {
  font-size: 9pt;
  color: #666;
  list-style: none;
}

details.sift-quote > summary::-webkit-details-marker {
  display: none;
}

details.sift-quote > summary::before {
  content: '••• ';
}

details.sift-quote[open] > summary::before {
  content: '▾ ';
}
`,title:r})===`blocked`){s(`Printing is unavailable in this environment.`);return}n()}catch{s(`Sift could not build the print document for this message.`)}finally{y(!1)}};return p.jsxs(e,{open:t,onClose:n,title:`Print`,children:[p.jsxs(`p`,{style:{margin:`0 0 14px`,fontSize:13,lineHeight:1.5,color:`var(--fg-2)`},children:[`Prints a header with the subject, sender, recipients and date, then`,` `,d&&d.trim()?`the message body as it was authored`:`the message body as plain text`,`.`,m?` Quoted replies are expanded.`:` Quoted replies stay hidden.`]}),p.jsx(`div`,{style:{marginBottom:16},children:p.jsx(c,{checked:m,onChange:h,label:`Include collapsed quoted text`})}),b&&p.jsx(`p`,{style:{margin:`0 0 14px`,fontSize:12,color:`var(--warning)`},children:b}),p.jsxs(`div`,{style:{display:`flex`,justifyContent:`flex-end`,gap:8},children:[p.jsx(i,{variant:`secondary`,onClick:n,disabled:_,children:`Cancel`}),p.jsx(i,{variant:`primary`,onClick:()=>void S(),disabled:_,children:_?`Opening print…`:`Print…`})]})]})}export{y as PrintDialog};