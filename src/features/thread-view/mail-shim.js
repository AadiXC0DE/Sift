// Trusted classic script loaded by opaque-origin email frames.
(function () {
  // Every message carries the frame's random token (P9.2): the parent rejects a
  // payload that does not match the frame it was posted from.
  var TOKEN = document.currentScript.dataset.token;
  function post(m) {
    parent.postMessage({ __sift: true, token: TOKEN, ...m }, '*');
  }
  // Mail that is laid out for a wider window is made smaller as a whole, like on
  // a phone, instead of being cut off or squeezed. Below this it would be too
  // small to read, and the rest scrolls sideways.
  var SMALLEST = 0.6;
  var scale = 1;
  var fittedFor = 0;

  function setBody(name, value) {
    if (value) document.body.style.setProperty(name, value, 'important');
    else document.body.style.removeProperty(name);
  }

  function fit() {
    var body = document.body;
    var room = window.innerWidth;
    if (!body || !room) return;
    fittedFor = room;
    if (scale !== 1) {
      ['width', 'max-width', 'transform', 'transform-origin'].forEach(function (name) {
        setBody(name, '');
      });
      scale = 1;
    }
    var needs = Math.max(document.documentElement.scrollWidth, body.scrollWidth);
    if (needs > room + 1) {
      scale = Math.max(SMALLEST, room / needs);
      // With the room it needs, words may wrap differently and need no more.
      setBody('width', room / scale + 'px');
      setBody('max-width', 'none');
      setBody('transform-origin', '0 0');
      setBody('transform', 'scale(' + scale + ')');
    }
    for (var i = 0; i < document.images.length; i++) mendPicture(document.images[i]);
  }

  // A picture that had to become narrower keeps its shape.
  function mendPicture(img) {
    var wanted = parseFloat(img.getAttribute('width') || img.style.width);
    var percent = /%/.test(img.getAttribute('width') || img.style.width || '');
    if (!wanted || percent || img.style.height === 'auto') return;
    var tall = img.hasAttribute('height') || img.style.height;
    if (tall && img.offsetWidth > 1 && img.offsetWidth < wanted - 1) {
      img.style.setProperty('height', 'auto', 'important');
    }
  }

  // Cut-up pictures in tables were made for a mode in which a line with nothing
  // but a picture is as high as the picture. In a frame like this one it always
  // has room for letters too, and white lines run through the design.
  var INLINE = /^(A|SPAN|FONT|B|STRONG|I|EM|IMG|BR)$/;
  function closeGaps() {
    Array.prototype.forEach.call(document.images, function (img) {
      var block = img.parentNode;
      while (INLINE.test(block.nodeName)) block = block.parentNode;
      if (block === document.body || block.textContent.trim()) return;
      var all = block.querySelectorAll('*');
      for (var i = 0; i < all.length; i++) if (!INLINE.test(all[i].nodeName)) return;
      block.style.lineHeight = '0';
    });
  }

  function report() {
    var body = document.body;
    if (body && window.innerWidth !== fittedFor) fit();
    // Root scrollHeight is at least the iframe viewport, so using it prevents
    // the frame shrinking after a quote closes or a responsive layout reflows.
    var top = body ? Math.max(0, body.getBoundingClientRect().top) : 0;
    var h = body ? Math.max(body.scrollHeight, body.offsetHeight) * scale + top : 1;
    post({ type: 'size', height: Math.max(1, Math.ceil(h)) });
  }

  // What stands above a quote, so that something is left when it is folded.
  function hasTextBefore(node) {
    for (var n = node; n && n !== document.body; n = n.parentNode) {
      for (var p = n.previousSibling; p; p = p.previousSibling) {
        if (p.nodeName === 'STYLE' || p.nodeType === 8) continue;
        if (p.textContent.trim() || (p.querySelector && p.querySelector('img'))) return true;
      }
    }
    return false;
  }

  // Fold quoted history (Gmail, Apple Mail, Outlook, Yahoo). A forwarded message
  // is what the mail is about, and is never folded.
  var FORWARDED = /^\s*(-{2,}\s*\S.{0,60}?-{2,}|Begin forwarded message:)/i;

  function fold(nodes) {
    var wrap = document.createElement('details');
    wrap.className = 'sift-quote';
    var sum = document.createElement('summary');
    sum.textContent = 'Show quoted text';
    nodes[0].parentNode.insertBefore(wrap, nodes[0]);
    wrap.appendChild(sum);
    nodes.forEach(function (n) {
      wrap.appendChild(n);
    });
  }

  function collapseQuotes() {
    var quotes = document.querySelectorAll(
      '.gmail_quote, .yahoo_quoted, blockquote[type="cite"], blockquote.cite, [id$="divRplyFwdMsg"]',
    );
    Array.prototype.forEach.call(quotes, function (n) {
      if (n.closest('details.sift-quote')) return;
      if (FORWARDED.test(n.textContent) || !hasTextBefore(n)) return;
      var nodes = [n];
      // Outlook marks only the lines about the older message. Itself, it follows.
      if (/divRplyFwdMsg$/.test(n.id)) {
        for (var next = n.nextSibling; next; next = next.nextSibling) {
          if (next.nodeName !== 'SCRIPT') nodes.push(next);
        }
        var line = n.previousElementSibling;
        if (line && line.nodeName === 'HR') line.remove();
      }
      fold(nodes);
    });
  }

  // Colors, as [red, green, blue, opacity].
  function rgba(css) {
    var n = (/^rgba?\((.*)\)$/.exec(css) || ['', '0 0 0 0'])[1].match(/[\d.]+/g).map(Number);
    return [n[0], n[1], n[2], n.length > 3 ? n[3] : 1];
  }

  function luminance(c) {
    var l = c.slice(0, 3).map(function (v) {
      v /= 255;
      return v <= 0.04 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
    });
    return 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2];
  }

  // The color behind the words of an element, pictures left out.
  function behind(el) {
    for (var n = el; n; n = n.parentElement) {
      var c = rgba(getComputedStyle(n).backgroundColor);
      if (c[3] > 0.5) return c;
    }
    return [255, 255, 255, 1];
  }

  // The luminance of the first words in here that can't be told from what is
  // behind them, or -1.
  function lostWords(el) {
    var walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT, null);
    for (var node; (node = walker.nextNode());) {
      var parent = node.parentElement;
      if (!node.data.trim() || /^(STYLE|SCRIPT)$/.test(parent.nodeName)) continue;
      var look = getComputedStyle(parent);
      // Preview lines are hidden on purpose.
      if (parseFloat(look.fontSize) < 6 || look.visibility === 'hidden' || !parent.offsetHeight) continue;
      var text = luminance(rgba(look.color));
      var back = luminance(behind(parent));
      if ((Math.max(text, back) + 0.05) / (Math.min(text, back) + 0.05) < 2) return text;
    }
    return -1;
  }

  // White words on a picture that is blocked or gone would be white on white.
  function standIn(el) {
    var words = lostWords(el);
    if (words >= 0) el.style.setProperty('background-color', words > 0.3 ? '#4b5563' : '#fff', 'important');
  }

  var BLOCKED = /url\("?data:image\/gif;base64,R0lGODlhAQABAIAAAAAAAP/;

  function mendColors() {
    var body = document.body;
    var inverted = body.classList.contains('sift-mail-inverted');
    var surface = inverted ? 'sift-mail-inverted' : 'sift-mail-light';
    if (!body.classList.contains(surface)) return;
    // A message that colors only the root: our white page would lie on top.
    var root = rgba(getComputedStyle(document.documentElement).backgroundColor);
    body.classList.remove(surface);
    var clear = !rgba(getComputedStyle(body).backgroundColor)[3];
    body.classList.add(surface);
    if (root[3] && clear) body.style.setProperty('background-color', 'transparent');

    var inStyles = Array.prototype.some.call(document.querySelectorAll('body style'), function (s) {
      return /url\(/i.test(s.textContent);
    });
    var some = inStyles ? '*' : '[background], [style*="url(" i]';
    [body].concat(Array.prototype.slice.call(body.querySelectorAll(some))).forEach(function (el) {
      var look = getComputedStyle(el);
      var image = look.backgroundImage;
      if (!/url\(/.test(image)) return;
      if (BLOCKED.test(image)) return standIn(el);
      if (inverted && el !== body && !el.parentElement.closest('[data-sift-picture]')) {
        // Turned back as a whole, so its words need the page they were made for.
        var page = behind(el);
        el.setAttribute('data-sift-picture', '');
        el.style.setProperty('background-color', 'rgb(' + page.slice(0, 3).join(',') + ')', 'important');
      }
      if (/gradient\(/.test(image) || lostWords(el) < 0) return;
      var probe = new Image();
      probe.onerror = function () {
        standIn(el);
      };
      probe.src = /url\("?([^")]*)/.exec(image)[1];
    });
  }

  [mendColors, collapseQuotes, closeGaps, fit].forEach(function (step) {
    try {
      step();
    } catch (e) {}
  });

  var ro = new ResizeObserver(report);
  ro.observe(document.documentElement);
  if (document.body) ro.observe(document.body);

  window.addEventListener('load', function () {
    fit();
    report();
    setTimeout(report, 100);
    setTimeout(report, 400);
  });
  // Web fonts and images change metrics after load.
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(report);
  document.addEventListener(
    'load',
    function (e) {
      if (!e.target || e.target.tagName !== 'IMG') return;
      // Only now is it known how wide it is.
      fit();
      report();
    },
    true,
  );
  document.addEventListener(
    'error',
    function (e) {
      if (e.target && e.target.tagName === 'IMG') report();
    },
    true,
  );

  document.addEventListener('click', function (e) {
    var a = e.target.closest ? e.target.closest('a') : null;
    if (a) {
      e.preventDefault();
      post({ type: 'link', href: a.getAttribute('href'), text: a.textContent.slice(0, 120) });
      return;
    }
  });
  var hoverT = null;
  document.addEventListener('mouseover', function (e) {
    var a = e.target.closest ? e.target.closest('a') : null;
    if (a) {
      clearTimeout(hoverT);
      hoverT = setTimeout(function () {
        post({ type: 'hover', href: a.getAttribute('href') });
      }, 300);
    }
  });
  // Clear the link preview as soon as the pointer leaves the link (or the
  // document), so it does not linger over the message.
  document.addEventListener('mouseout', function (e) {
    var a = e.target.closest ? e.target.closest('a') : null;
    if (!a) return;
    var to = e.relatedTarget;
    if (to && to.closest && to.closest('a') === a) return;
    clearTimeout(hoverT);
    post({ type: 'hover', href: '' });
  });
  window.addEventListener('blur', function () {
    clearTimeout(hoverT);
    post({ type: 'hover', href: '' });
  });
  document.addEventListener('keydown', function (e) {
    // Cmd/Ctrl+F inside the message asks the app to open its own find bar
    // (P9.3): the chord belongs to the app, so mail HTML never sees it.
    if ((e.metaKey || e.ctrlKey) && !e.altKey && (e.key === 'f' || e.key === 'F')) {
      e.preventDefault();
      post({ type: 'find-open' });
      return;
    }
    // Escape only leaves the frame while a find the app started is live, so an
    // unmodified Escape inside mail HTML keeps its own meaning (P9.3).
    if (e.key === 'Escape' && findActive) {
      post({ type: 'find-escape' });
      return;
    }
    // Navigation only, and only without modifiers: a modifier chord belongs to
    // the app's own windows, not to mail HTML (P9.2).
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.isComposing || e.keyCode === 229) return;
    var map = { ArrowDown: 'j', ArrowUp: 'k' };
    var key = map[e.key] || e.key;
    if (['j', 'k', 'e', '#', 's', 'h', 'l', 'r', 'n', 'p', 'o', '/'].includes(key)) {
      e.preventDefault();
      post({ type: 'key', key: key });
    }
  });
  document.addEventListener('contextmenu', function (e) {
    var t = e.target;
    if (!(t.closest && (t.closest('a') || t.closest('img')))) e.preventDefault();
  });
  // find-in-thread (P9.3)
  // The frame is sandboxed with an opaque origin, so the app cannot call in:
  // a search arrives as a postMessage carrying this frame's token, and every
  // answer goes back the same way.
  var findMarks = []; // highlight wrappers, in document order
  var findIndex = -1; // 0-based position within findMarks
  var findActive = false; // a find started by the app is live

  // Merge the text nodes that splitText created back into their parents, so the
  // message reads exactly as it shipped and the next scan starts clean.
  function unwrapMarks() {
    var marks = document.querySelectorAll('mark.__sift-hl');
    var parents = [];
    for (var i = 0; i < marks.length; i++) {
      var m = marks[i];
      var p = m.parentNode;
      if (!p) continue;
      p.replaceChild(document.createTextNode(m.textContent), m);
      if (parents.indexOf(p) < 0) parents.push(p);
    }
    for (var j = 0; j < parents.length; j++) {
      if (parents[j].normalize) parents[j].normalize();
    }
    findMarks = [];
  }

  function isOwnMark(node) {
    return node.nodeName === 'MARK' && String(node.className || '').indexOf('__sift-hl') >= 0;
  }

  // Never search our own highlight text, or the frame's own script/style nodes
  // — neither is message content, and marking them would corrupt it.
  function skipText(node) {
    var p = node.parentNode;
    while (p && p.nodeType === 1) {
      if (isOwnMark(p)) return true;
      var tag = p.nodeName;
      if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'NOSCRIPT' || tag === 'TEXTAREA' || tag === 'TITLE')
        return true;
      p = p.parentNode;
    }
    return false;
  }

  // Every non-overlapping occurrence, left to right, across all text nodes —
  // a match count has to describe the message, not one hit per text node.
  function scanText(q) {
    var needle = q.toLowerCase();
    var walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, null);
    var nodes = [];
    var node;
    while ((node = walker.nextNode())) {
      if (!skipText(node)) nodes.push(node);
    }
    var found = [];
    for (var i = 0; i < nodes.length; i++) {
      var rest = nodes[i];
      while (rest) {
        var at = rest.textContent.toLowerCase().indexOf(needle);
        if (at < 0) break;
        var mid = rest.splitText(at);
        var tail = mid.splitText(needle.length);
        var mark = document.createElement('mark');
        mark.className = '__sift-hl';
        mark.setAttribute('data-sift-match', String(found.length + 1));
        mark.style.background = 'var(--sift-mark)';
        mark.style.color = 'var(--sift-mark-text, inherit)';
        mid.parentNode.insertBefore(mark, mid);
        mark.appendChild(mid);
        found.push(mark);
        rest = tail;
      }
    }
    return found;
  }

  function activate(idx) {
    for (var i = 0; i < findMarks.length; i++) {
      var active = i === idx;
      findMarks[i].className = active ? '__sift-hl __sift-hl-active' : '__sift-hl';
      findMarks[i].style.background = active ? 'var(--sift-mark-active)' : 'var(--sift-mark)';
      findMarks[i].style.color = 'var(--sift-mark-text, inherit)';
    }
    if (idx >= 0 && findMarks[idx] && findMarks[idx].scrollIntoView) {
      try {
        findMarks[idx].scrollIntoView({ block: 'center' });
      } catch (e) {}
    }
  }

  // A reset request re-scans the whole message and lands on match 1; otherwise
  // the current match moves one step, wrapping at either end.
  window.__siftFind = function (q, direction, reset) {
    var text = typeof q === 'string' ? q : '';
    if (!text) {
      unwrapMarks();
      findIndex = -1;
      findActive = false;
      return { count: 0, index: 0 };
    }
    findActive = true;
    // A scan that had to run anyway (fresh body, or the first Next after a
    // reload) already points at match 1, so it does not also step.
    var rescanned = false;
    if (reset || !findMarks.length) {
      unwrapMarks();
      findMarks = scanText(text);
      findIndex = 0;
      rescanned = true;
    }
    if (findMarks.length && !rescanned) {
      var step = direction < 0 ? -1 : 1;
      findIndex = (findIndex + step + findMarks.length) % findMarks.length;
    }
    if (!findMarks.length) findIndex = -1;
    activate(findIndex);
    return { count: findMarks.length, index: findIndex < 0 ? 0 : findIndex + 1 };
  };

  window.addEventListener('message', function (e) {
    // The token ties the request to this frame; a source check alone cannot
    // separate two frames that share an origin.
    if (e.source !== parent) return;
    var d = e.data;
    if (!d || typeof d !== 'object' || d.__siftFindReq !== true) return;
    if (d.token !== TOKEN || d.type !== 'find') return;
    var res = window.__siftFind(d.q, d.direction, d.reset);
    post({ type: 'find-result', count: res.count, index: res.index });
    // Highlighting changes line wrapping, so the frame has to re-report.
    report();
  });
})();
