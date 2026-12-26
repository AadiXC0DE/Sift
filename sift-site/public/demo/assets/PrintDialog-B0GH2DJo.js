import{At as e,On as t,Pn as n,in as r,jn as i,jt as a}from"./index.e2e-BLxih1lp.js";import{t as o}from"./Switch--1yt3R4d.js";import{t as s}from"./plainText-DSvGa69_.js";var c=n(i(),1),l=[`.gmail_quote`,`.yahoo_quoted`,`[id^="divRplyFwdMsg"]`,`blockquote[type="cite"]`,`blockquote.cite`,`#divRplyFwdMsg`],u=`
html, body { margin: 0; padding: 0; background: #fff; color: #000; }
@page { margin: 16mm; }
table, thead, tbody, tfoot, tr, td, th, img { page-break-inside: avoid; break-inside: avoid; }
/* A printed <details> whose content is closed still prints the summary, so a
   collapsed quote is hidden outright instead of relying on the element. */
details.sift-quote[data-sift-quote="collapsed"] { display: none; }
`;function d(e){let{subject:n,from:r,to:i,date:a,html:o,text:c,includeQuoted:d,css:f,title:p}=e,m=e.cc??[],h=[[`From`,r],[`Date`,Number.isFinite(a)?t(new Date(a),`PPPp`):`Unknown date`],[`To`,i]];m.length&&h.push([`Cc`,m.join(`, `)]);let g=h.map(([e,t])=>`    <div class="sift-print-row"><span class="sift-print-label">${s(e)}</span><span class="sift-print-value">${s(t)}</span></div>`).join(`
`);return`<!doctype html>
<html>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${s(p??n)}</title>
<style>${f}${u}</style>
</head>
<body>
  <header class="sift-print-head">
    <h1 class="sift-print-subject">${s(n)}</h1>
${g}
  </header>
${function(e,t,n){if(e&&e.trim()){let t=new DOMParser().parseFromString(e.replace(/<script\b[^>]*>[\s\S]*?<\/script\s*>/gi,``).replace(/<script\b[\s\S]*$/i,``).replace(/<\/script\s*>/gi,``),`text/html`);for(let e of Array.from(t.querySelectorAll(`script`)))e.remove();return function(e,t){let n=e.ownerDocument;for(let r of Array.from(e.querySelectorAll(l.join(`, `)))){if(r.closest(`details.sift-quote`))continue;let e=n.createElement(`details`);e.className=`sift-quote`,t?e.setAttribute(`open`,``):e.setAttribute(`data-sift-quote`,`collapsed`);let i=n.createElement(`summary`);i.textContent=`Show quoted text`,r.parentNode?.insertBefore(e,r),e.append(i,r)}}(t.body,n),`<div class="sift-print-body">${t.body.innerHTML}</div>`}return`<div class="sift-print-body"><pre class="sift-print-text">${s(t??``)}</pre></div>`}(o,c,d)}
</body>
</html>
`}var f=r(),p=1500,m=500,h=`data-sift-print`;function g(e){return e!==null&&typeof e.print==`function`}async function _(e){let t=document.createElement(`iframe`);t.setAttribute(h,``),t.setAttribute(`aria-hidden`,`true`),t.tabIndex=-1,t.style.position=`fixed`,t.style.left=`-10000px`,t.style.top=`0`,t.style.width=`1px`,t.style.height=`1px`,t.style.border=`0`,document.body.appendChild(t);try{if(!g(t.contentWindow))return`blocked`;let n=new Promise(e=>{let n=0,r=()=>{window.clearTimeout(n),t.removeEventListener(`load`,r),e()};n=window.setTimeout(r,p),t.addEventListener(`load`,r)});t.srcdoc=d(e),await n;let r=t.contentWindow;if(!g(r))return`blocked`;let i=r.document.fonts?.ready;return i&&await Promise.race([i.catch(()=>void 0),new Promise(e=>window.setTimeout(e,m))]),r.focus(),r.print(),`printed`}finally{t.remove()}}function v({open:t,onClose:n,subject:r,from:i,to:s,cc:l,date:u,html:d,text:p}){let[m,g]=c.useState(!1),[v,y]=c.useState(!1),[b,x]=c.useState(null);c.useEffect(()=>{t?(g(!1),y(!1),x(null)):function(){for(let e of Array.from(document.querySelectorAll(`iframe[${h}]`)))e.remove()}()},[t]);let S=async()=>{y(!0);try{if(await _({subject:r,from:i,to:s,cc:l,date:u,html:d,text:p,includeQuoted:m,css:`/*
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
`,title:r})===`blocked`){x(`Printing is unavailable in this environment.`);return}n()}catch{x(`Sift could not build the print document for this message.`)}finally{y(!1)}};return f.jsxs(a,{open:t,onClose:n,title:`Print`,children:[f.jsxs(`p`,{style:{margin:`0 0 14px`,fontSize:13,lineHeight:1.5,color:`var(--fg-2)`},children:[`Prints a header with the subject, sender, recipients and date, then`,` `,d&&d.trim()?`the message body as it was authored`:`the message body as plain text`,`.`,m?` Quoted replies are expanded.`:` Quoted replies stay hidden.`]}),f.jsx(`div`,{style:{marginBottom:16},children:f.jsx(o,{checked:m,onChange:g,label:`Include collapsed quoted text`})}),b&&f.jsx(`p`,{style:{margin:`0 0 14px`,fontSize:12,color:`var(--warning)`},children:b}),f.jsxs(`div`,{style:{display:`flex`,justifyContent:`flex-end`,gap:8},children:[f.jsx(e,{variant:`secondary`,onClick:n,disabled:v,children:`Cancel`}),f.jsx(e,{variant:`primary`,onClick:()=>void S(),disabled:v,children:v?`Opening print…`:`Print…`})]})]})}export{v as PrintDialog};