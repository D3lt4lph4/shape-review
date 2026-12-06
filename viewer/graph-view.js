/* Canvas view of one package at a time: its child packages ("towns") and classes, the links among them, and stubs for
   dependencies that leave the package. Tapping a town zooms in; the class level shows a class's changed methods and
   the classes it gained or lost links with. Classic script: sets window.GraphView. Needs window.GraphModel. */
(function () {
  'use strict';
  var GM = window.GraphModel;
  var COL = { text: '#e6f0ff', muted: '#9db8d9', unchanged: '#8fb4de', added: '#7ee0c3', removed: '#ff9d6b', changed: '#ffd866' };
  var SANS = "'IBM Plex Sans', 'Segoe UI', system-ui, sans-serif";
  var MONO = "'IBM Plex Mono', Consolas, 'Courier New', monospace";
  var NAME_BG = 'rgba(13,43,80,0.92)', DURATION = 450;

  function colorOf(status) { return COL[status] || COL.unchanged; }
  function clamp(v, a, b) { return v < a ? a : v > b ? b : v; }
  function rgba(hex, a) { var n = parseInt(hex.slice(1), 16); return 'rgba(' + (n >> 16) + ',' + ((n >> 8) & 255) + ',' + (n & 255) + ',' + a + ')'; }
  function ease(t) { return t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2; }
  function overlaps(a, b) { return !(a.x2 < b.x1 || a.x1 > b.x2 || a.y2 < b.y1 || a.y1 > b.y2); }

  function create(canvas, idx, opts) {
    opts = opts || {};
    var ctx = canvas.getContext('2d');
    var still = !!(window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches);
    var W = 0, H = 0, dpr = 1, dirty = true, dead = false, raf = 0;
    var cur = { pkg: GM.startPackage(idx), cls: null }, trans = null, hits = [], things = 0, showAll = false, big = false, showData = false, focusCls = null;

    function isPortrait() { return W < 620; }
    function dataOf(st) {
      if (st.cls) return GM.essClass(idx, st.cls, { portrait: isPortrait() });
      return big ? GM.bigPicture(idx, st.pkg, { portrait: isPortrait(), showData: showData }) : GM.packageView(idx, st.pkg, { portrait: isPortrait() });
    }
    // how a level is fitted to the canvas: screen = (ox + s * lx, oy + s * ly)
    function fit(st, d) {
      var b = d.layout ? d.layout.bounds : d.bounds, bottom = !st.cls && d.stubs && visibleStubs(d).length ? 66 : 0;
      var hw = st.cls ? Math.max(Math.abs(b.minX), Math.abs(b.maxX)) : (b.maxX - b.minX) / 2, hh = st.cls ? Math.max(Math.abs(b.minY), Math.abs(b.maxY)) : (b.maxY - b.minY) / 2;
      return { s: clamp(Math.min((W - 28) / (2 * hw + 28), (H - bottom - 20) / (2 * hh + 28)), 0.3, 1.5), ox: W / 2, oy: (H - bottom) / 2, bottom: bottom };
    }
    // screen position of an item of a level (a town containing package p, or class c)
    function itemPos(st, pkg, cls) {
      var d = dataOf(st), M = fit(st, d), it = null;
      if (st.cls) return { x: M.ox + M.s * d.centre.lx, y: M.oy + M.s * d.centre.ly, r: 30 };
      if (!d.items) return null;
      d.items.forEach(function (t) { if ((cls && t.cls === cls) || (pkg && t.kind === 'town' && GM.pathTo(pkg).indexOf(t.pkg) >= 0)) it = t; });
      return it ? { x: M.ox + M.s * it.lx, y: M.oy + M.s * it.ly, r: it.r * M.s } : null;
    }

    /* ---------- navigation ---------- */
    // on a phone the class level is a long list: give the canvas the height it needs instead of squeezing it
    function fitHeight() {
      var wrap = canvas.parentNode, want = '';
      if (W && cur.cls && isPortrait()) { var b = dataOf(cur).bounds; want = clamp(Math.ceil(b.maxY - b.minY + 70), 440, 1500) + 'px'; }
      else if (W && !cur.cls) { var d0 = dataOf(cur), b0 = d0.layout.bounds; want = big ? clamp(Math.ceil((b0.maxY - b0.minY) + 170), 420, 3600) + 'px' : clamp(Math.ceil((b0.maxY - b0.minY) * 0.85 + 150), 420, 1300) + 'px'; }
      if (wrap && wrap.style.height !== want) wrap.style.height = want;
    }
    function emit() { fitHeight(); if (opts.onChange) opts.onChange({ pkg: cur.pkg, selected: cur.cls, big: big, focus: focusCls }); dirty = true; }
    function setFocus(c) { focusCls = c || null; dirty = true; if (opts.onFocus) opts.onFocus(focusCls); }
    function setBig(on) { big = !!on; focusCls = null; fitHeight(); dirty = true; if (opts.onFocus) opts.onFocus(null); emit(); }
    function setShowData(on) { showData = !!on; dirty = true; fitHeight(); }
    function focusClass(c) { if (typeof c === 'string') c = idx.classes.filter(function (k) { return k.name === c; })[0]; if (!c) return; if (!big) setBig(true); if (cur.pkg !== c.pkg && !GM.inside(c, cur.pkg)) goPackage(c.pkg, { instant: true }); setFocus(c); }
    function move(next, kind, anchor, instant) {
      if (!instant && !still) trans = { from: cur, to: next, kind: kind, anchor: anchor, t0: performance.now() };
      else trans = null;
      cur = next; emit();
    }
    function goPackage(p, o) {
      if (focusCls) { focusCls = null; if (opts.onFocus) opts.onFocus(null); }
      if (typeof p === 'string') { var nt = GM.navTarget(idx, '#pkg-' + p); if (!nt) return; p = nt.pkg; }
      var instant = !!(o && o.instant);
      var live = !instant && W > 0;
      if (cur.cls && cur.pkg === p) { move({ pkg: p, cls: null }, 'out', live ? itemPos({ pkg: p, cls: null }, null, cur.cls) : null, instant); return; }
      if (p === cur.pkg && !cur.cls) return;
      var next = { pkg: p, cls: null };
      if (GM.pathTo(p).indexOf(cur.pkg) >= 0) move(next, 'in', live ? itemPos(cur, p, null) : null, instant);                   // p is below the current package
      else if (GM.pathTo(cur.pkg).indexOf(p) >= 0) move(next, 'out', live ? itemPos(next, cur.pkg, null) : null, instant);     // p is above it
      else move(next, 'fade', null, instant);
    }
    function selectClass(c, o) {
      if (typeof c === 'string') c = idx.clsById[c];
      if (!c || cur.cls === c) return;
      var instant = !!(o && o.instant), next = { pkg: c.pkg, cls: c };
      if (cur.pkg === c.pkg && !cur.cls && !instant && W > 0) move(next, 'in', itemPos(cur, null, c), instant); else move(next, 'fade', null, instant);
    }
    function clearSelection() { if (cur.cls) goPackage(cur.pkg); }
    function up() {
      if (cur.cls) { clearSelection(); return; }
      var par = GM.unitHead(cur.pkg).parentPkg;
      if (par) goPackage(par);
    }

    /* ---------- drawing helpers ---------- */
    function runsW(runs) { var w = 0; runs.forEach(function (r) { ctx.font = r.f; w += ctx.measureText(r.t).width; }); return w; }
    function drawRuns(runs, x, y, align, alpha) {
      var w = runsW(runs), xx = align === 'left' ? x : align === 'right' ? x - w : x - w / 2;
      ctx.textAlign = 'left'; ctx.globalAlpha = alpha; ctx.lineJoin = 'round';
      runs.forEach(function (r) { ctx.font = r.f; ctx.lineWidth = 3.5; ctx.strokeStyle = NAME_BG; ctx.strokeText(r.t, xx, y); ctx.fillStyle = r.c; ctx.fillText(r.t, xx, y); xx += ctx.measureText(r.t).width; });
      ctx.globalAlpha = 1;
    }
    function runsBox(runs, x, y, align, size) {
      var w = runsW(runs), x1 = align === 'left' ? x : align === 'right' ? x - w : x - w / 2;
      return { x1: x1 - 2, x2: x1 + w + 2, y1: y - size, y2: y + 4 };
    }
    function dotBox(x, y, r) { return { x1: x - r - 2, x2: x + r + 2, y1: y - r - 2, y2: y + r + 2 }; }
    // a thing is placed only when none of its boxes touches one already placed; unplaced things are not drawn at all
    function placeThings(list, placed) {
      list.sort(function (a, b) { return a.pri - b.pri; });
      list.forEach(function (t) {
        var ok = true;
        if (!t.force) for (var i = 0; i < t.boxes.length && ok; i++) for (var k = 0; k < placed.length; k++) if (overlaps(t.boxes[i], placed[k])) { ok = false; break; }
        t.placed = ok;
        if (ok) t.boxes.forEach(function (b) { placed.push(b); });
      });
    }
    function essDot(c, x, y, r, alpha, muted) {
      var col = muted ? COL.unchanged : colorOf(c.status), kind = GM.kindOf(c), shaped = r >= 5;
      ctx.save(); ctx.globalAlpha = alpha; ctx.beginPath();
      if (shaped && kind === 'enum') ctx.roundRect(x - r * 0.9, y - r * 0.9, r * 1.8, r * 1.8, r * 0.5);
      else if (shaped && kind === 'record') { ctx.translate(x, y); ctx.rotate(Math.PI / 4); ctx.roundRect(-r * 0.82, -r * 0.82, r * 1.64, r * 1.64, r * 0.34); }
      else ctx.arc(x, y, r, 0, Math.PI * 2);
      if (c.status === 'removed') { ctx.strokeStyle = col; ctx.lineWidth = 2; ctx.setLineDash([3, 3]); ctx.stroke(); ctx.setLineDash([]); }
      else { ctx.shadowColor = col; ctx.shadowBlur = muted ? 0 : 12; ctx.fillStyle = col; ctx.fill(); ctx.shadowBlur = 0; }
      ctx.restore();
      if (shaped && c.status !== 'removed' && kind === 'interface') { ctx.globalAlpha = alpha; ctx.beginPath(); ctx.arc(x, y, r * 0.5, 0, Math.PI * 2); ctx.strokeStyle = '#0d2b50'; ctx.lineWidth = Math.max(1, r * 0.16); ctx.stroke(); }
      ctx.globalAlpha = 1;
    }
    function hintRuns(c, f) {
      var runs = [];
      if (c.role) runs.push({ t: c.role, f: f, c: COL.muted });
      var sp = runs.length ? '  ' : '';
      if (c.status === 'added') runs.push({ t: sp + 'new', f: f, c: COL.added });
      else if (c.status === 'removed') runs.push({ t: sp + 'removed', f: f, c: COL.removed });
      else if (c.status === 'changed') { runs.push({ t: sp + '+' + c.linesAdded, f: f, c: COL.added }); runs.push({ t: ' -' + c.linesRemoved, f: f, c: COL.removed }); }
      return runs;
    }
    function pill(x, y, w, h, stroke, alpha) {
      ctx.globalAlpha = alpha; ctx.beginPath(); ctx.roundRect(x - w / 2, y - h / 2, w, h, h / 2);
      ctx.fillStyle = 'rgba(143,180,222,0.14)'; ctx.fill(); ctx.strokeStyle = stroke; ctx.lineWidth = 1.4; ctx.stroke(); ctx.globalAlpha = 1;
    }
    /* ---------- package level ---------- */
    /* ---------- big picture: bands of named classes and the wiring between them ---------- */
    function roundRectPath(x, y, w, h, r) { ctx.beginPath(); ctx.roundRect(x, y, w, h, r); }
    function bigArrow(x1, y1, x2, y2, status, alpha) {
      var ang = Math.atan2(y2 - y1, x2 - x1), col = colorOf(status), hl = 7, hw = 3.2;
      ctx.globalAlpha = alpha; ctx.strokeStyle = col; ctx.fillStyle = col; ctx.lineWidth = status === 'unchanged' ? 1 : 1.5; ctx.setLineDash(status === 'removed' ? [5, 4] : []);
      ctx.beginPath(); ctx.moveTo(x1, y1); ctx.lineTo(x2 - Math.cos(ang) * hl * 0.7, y2 - Math.sin(ang) * hl * 0.7); ctx.stroke(); ctx.setLineDash([]);
      ctx.beginPath(); ctx.moveTo(x2, y2); ctx.lineTo(x2 - Math.cos(ang) * hl + Math.sin(ang) * hw, y2 - Math.sin(ang) * hl - Math.cos(ang) * hw);
      ctx.lineTo(x2 - Math.cos(ang) * hl - Math.sin(ang) * hw, y2 - Math.sin(ang) * hl + Math.cos(ang) * hw); ctx.closePath(); ctx.fill(); ctx.globalAlpha = 1;
    }
    function drawBig(st, d, M, a, record) {
      var s = M.s, focusIds = focusCls ? GM.bigNeighbours(d, focusCls) : null;
      function X(lx) { return M.ox + s * lx; } function Y(ly) { return M.oy + s * ly; }
      d.bands.forEach(function (b) {
        roundRectPath(X(b.x), Y(b.y), b.w * s, b.h * s, 12); ctx.globalAlpha = a; ctx.fillStyle = 'rgba(143,180,222,0.05)'; ctx.fill(); ctx.strokeStyle = 'rgba(143,180,222,0.16)'; ctx.lineWidth = 1; ctx.stroke(); ctx.globalAlpha = 1;
        drawRuns([{ t: b.label, f: '600 12.5px ' + SANS, c: COL.text }, { t: '  ' + b.classes.length + (b.classes.length === 1 ? ' class' : ' classes'), f: '11px ' + SANS, c: COL.muted }], X(b.x) + 12, Y(b.y) + 20, 'left', a);
        b.captions.forEach(function (c) { drawRuns([{ t: c.text, f: '10.5px ' + SANS, c: COL.muted }], X(c.x) + 2, Y(c.y) + 3, 'left', a * 0.8); });
      });
      // arrows under the names; with a focus only the ones that touch it stay clear
      d.arrows.forEach(function (e) {
        var A = e.a, B = e.b, touch = !focusCls || e.a.cls === focusCls || e.b.cls === focusCls;
        var ax = X(A.x), ay = Y(A.y), bx = X(B.x), by = Y(B.y), p1 = whereOnBox(A, ax, ay, bx, by, s), p2 = whereOnBox(B, bx, by, ax, ay, s);
        bigArrow(p1.x, p1.y, p2.x, p2.y, e.status, a * (touch ? (e.status === 'unchanged' ? (focusCls ? 0.85 : 0.35) : 0.9) : 0.06));
      });
      var count_ = 0;
      d.bands.forEach(function (b) {
        b.pills.forEach(function (p) {
          var c = p.cls, x = X(p.x), y = Y(p.y), w = p.w * s, h = p.h * s, lit = !focusIds || focusIds[c.id], al = a * (lit ? 1 : 0.22);
          if (p.data) {
            roundRectPath(x - w / 2, y - h / 2, w, h, h / 2); ctx.globalAlpha = al * 0.9; ctx.fillStyle = '#0d2b50'; ctx.fill(); ctx.strokeStyle = c.status === 'unchanged' ? 'rgba(143,180,222,0.3)' : colorOf(c.status); ctx.lineWidth = 1; ctx.stroke(); ctx.globalAlpha = 1;
            drawRuns([{ t: c.name, f: '10px ' + MONO, c: c.status === 'unchanged' ? COL.muted : colorOf(c.status) }], x, y + 3.5, 'center', al * 0.9);
          } else {
            roundRectPath(x - w / 2, y - h / 2, w, h, h / 2); ctx.globalAlpha = al * 0.92; ctx.fillStyle = '#0d2b50'; ctx.fill();
            ctx.strokeStyle = c === focusCls ? COL.text : (c.status === 'unchanged' ? 'rgba(143,180,222,0.28)' : rgba(colorOf(c.status), 0.7)); ctx.lineWidth = c === focusCls ? 1.8 : 1; ctx.stroke(); ctx.globalAlpha = 1;
            essDot(c, x - w / 2 + 11 * s, y, 4, al, c.status === 'unchanged');
            if (GM.kindOf(c) === 'abstract') { ctx.globalAlpha = al * 0.7; ctx.beginPath(); ctx.arc(x - w / 2 + 11 * s, y, 6.4, 0, Math.PI * 2); ctx.strokeStyle = colorOf(c.status); ctx.lineWidth = 1; ctx.stroke(); ctx.globalAlpha = 1; }
            drawRuns([{ t: c.name, f: (c.status === 'unchanged' ? '' : '600 ') + '11.5px ' + MONO, c: c.status === 'unchanged' ? '#c5d8ef' : colorOf(c.status) }], x - w / 2 + 22 * s, y + 4, 'left', al);
          }
          count_++;
          if (record) hits.push({ t: 'bigclass', cls: c, box: { x1: x - w / 2 - 2, x2: x + w / 2 + 2, y1: y - h / 2 - 3, y2: y + h / 2 + 3 } });
        });
        b.chips.forEach(function (ch) {
          var x = X(ch.x), y = Y(ch.y), pw = ch.w * s;
          pill(x, y, pw, 26, /changed/.test(ch.label) ? 'rgba(255,216,102,0.8)' : 'rgba(157,184,217,0.5)', a); drawRuns([{ t: ch.label, f: '600 12px ' + SANS, c: COL.text }], x, y + 4, 'center', a);
          if (record) hits.push({ t: 'chip', chip: ch, box: { x1: x - pw / 2 - 4, x2: x + pw / 2 + 4, y1: y - 19, y2: y + 19 } });
        });
      });
      if (record) things = count_;
      var st2 = stubsStrip(d, a, record); if (st2 > 0) drawRuns([{ t: '+' + st2 + ' more places', f: '11px ' + SANS, c: COL.muted }], W - 10, H - 8, 'right', a);
    }
    // the strip of outside destinations along the bottom edge (drawn directly; returns how many did not fit)
    function stubsStrip(d, a, record) {
      var sty = H - 56, runsList = visibleStubs(d).map(function (s2) {
        var changed = s2.added + s2.removed > 0;
        return { st: s2, changed: changed, runs: [{ t: s2.label + ' ', f: '600 12px ' + SANS, c: COL.text }, { t: changed ? (s2.added ? '+' + s2.added : '') + (s2.removed ? (s2.added ? ' ' : '') + '-' + s2.removed : '') : String(s2.count), f: '600 12px ' + SANS, c: changed ? colorOf(s2.status) : COL.muted }] };
      }), used = 0, n = 0;
      runsList.forEach(function (r) { r.w = runsW(r.runs); });
      while (n < runsList.length && used + runsList[n].w + 18 <= W - 24) { used += runsList[n].w + 18; n++; }
      var left = runsList.length - n; runsList = runsList.slice(0, n);
      var gap = n ? (W - 24 - runsList.reduce(function (s3, r) { return s3 + r.w; }, 0)) / (n + 1) : 0, cx = 12 + gap;
      runsList.forEach(function (r) {
        var x = cx + r.w / 2; cx += r.w + gap;
        ctx.globalAlpha = 0.9 * a; ctx.strokeStyle = colorOf(r.changed ? r.st.status : 'unchanged'); ctx.lineWidth = 2; ctx.beginPath(); ctx.moveTo(x, sty - 6); ctx.lineTo(x, sty + 10); ctx.stroke(); ctx.globalAlpha = 1;
        drawRuns(r.runs, x, sty + 28, 'center', a);
        if (record) hits.push({ t: 'stub', stub: r.st, box: { x1: x - Math.max(40, r.w / 2 + 6), x2: x + Math.max(40, r.w / 2 + 6), y1: sty - 10, y2: sty + 34 } });
      });
      return left + (d.moreStubs || 0);
    }

    var labelSpecs = [];
    function visibleStubs(d) { return d.stubs.filter(function (s) { return showAll || s.added + s.removed > 0; }); }
    function whereOnBox(it, cx, cy, tx, ty, s) {   // where the line from the centre of a box towards (tx, ty) leaves the box
      var dx = tx - cx, dy = ty - cy, hw = it.w / 2 * s + 3, hh = it.h / 2 * s + 3;
      if (!dx && !dy) return { x: cx, y: cy };
      var k = Math.min(dx ? hw / Math.abs(dx) : Infinity, dy ? hh / Math.abs(dy) : Infinity);
      return { x: cx + dx * k, y: cy + dy * k };
    }
    // a plain line of constant width with an arrowhead at the end that is depended on
    function arrow(x1, y1, x2, y2, status, alpha, up, cx, cy) {
      var col = colorOf(status), curved = cx != null, ang = curved ? Math.atan2(y2 - cy, x2 - cx) : Math.atan2(y2 - y1, x2 - x1), hl = up ? 13 : 11, hw = up ? 6.5 : 5.5;
      ctx.globalAlpha = alpha; ctx.strokeStyle = col; ctx.fillStyle = col; ctx.lineWidth = up ? 2.4 : 2; ctx.setLineDash(status === 'removed' ? [7, 6] : []);
      ctx.beginPath(); ctx.moveTo(x1, y1);
      var ex = x2 - Math.cos(ang) * hl * 0.8, ey = y2 - Math.sin(ang) * hl * 0.8;
      if (curved) ctx.quadraticCurveTo(cx, cy, ex, ey); else ctx.lineTo(ex, ey);
      ctx.stroke(); ctx.setLineDash([]);
      ctx.beginPath(); ctx.moveTo(x2, y2); ctx.lineTo(x2 - Math.cos(ang) * hl + Math.sin(ang) * hw, y2 - Math.sin(ang) * hl - Math.cos(ang) * hw);
      ctx.lineTo(x2 - Math.cos(ang) * hl - Math.sin(ang) * hw, y2 - Math.sin(ang) * hl + Math.cos(ang) * hw); ctx.closePath(); ctx.fill();
      ctx.globalAlpha = 1;
    }
    function drawPackage(st, d, M, a, record) {
      var s = M.s, list = [], pos = {}, fsN = clamp(12.5 * Math.min(s, 1.2), 10.5, 14), fsS = clamp(10.5 * Math.min(s, 1.2), 9.5, 11.5);
      var MONOF = fsN + 'px ' + MONO, MONOB = '600 ' + fsN + 'px ' + MONO, SUBF = fsS + 'px ' + SANS;
      function X(lx) { return M.ox + s * lx; } function Y(ly) { return M.oy + s * ly; }
      // compact soft blobs for the towns, under the arrows
      d.items.forEach(function (it) {
        if (it.kind !== 'town') return;
        var x = X(it.lx), y = Y(it.ly), R = it.r * s, quiet = changedCount(it) === 0;
        var tint = it.status === 'changed' ? COL.changed : it.status === 'added' ? COL.added : it.status === 'removed' ? COL.removed : COL.unchanged;
        var g = ctx.createRadialGradient(x, y, 0, x, y, R * 1.08);
        g.addColorStop(0, rgba(tint, quiet ? 0.16 : 0.28)); g.addColorStop(0.85, rgba(tint, quiet ? 0.1 : 0.16)); g.addColorStop(1, rgba(tint, 0));
        ctx.globalAlpha = a; ctx.fillStyle = g; ctx.beginPath(); ctx.arc(x, y, R * 1.08, 0, Math.PI * 2); ctx.fill();
        ctx.beginPath(); ctx.arc(x, y, R, 0, Math.PI * 2); ctx.strokeStyle = rgba(tint, quiet ? 0.25 : 0.5); ctx.lineWidth = 1; ctx.stroke(); ctx.globalAlpha = 1;
      });
      d.items.forEach(function (it) {
        var x = X(it.lx), y = Y(it.ly);
        if (it.kind === 'town') {
          var quiet = changedCount(it) === 0, rs = it.r * s;
          var nameRuns = [{ t: it.label, f: '600 ' + (rs > 40 ? 15 : 14) + 'px ' + SANS, c: quiet ? COL.muted : COL.text }];
          var sub = GM.countLine(it).map(function (p) { return { t: p.t, f: '12px ' + SANS, c: p.status === 'unchanged' ? COL.muted : colorOf(p.status) }; });
          var yN = y - 2, yS = y + 14, boxes = [runsBox(nameRuns, x, yN, 'center', 16), runsBox(sub, x, yS, 'center', 12)];
          var t = { pri: 0, force: true, boxes: boxes, thing: true, key: it.key, x: x, y: y, r: rs, kind: 'town', it: it,
            draw: function () { drawRuns(nameRuns, x, yN, 'center', a * (quiet ? 0.85 : 1)); drawRuns(sub, x, yS, 'center', a * (quiet ? 0.8 : 1)); },
            hit: { t: 'town', pkg: it.leaf, cx: x, cy: y, r: rs + 8 } };
          pos[it.key] = t; list.push(t);
        } else {
          var c = it.cls, muted = c.status === 'unchanged', rd = Math.max(muted ? 4 : 5, it.r * s * 0.9);
          var dx = x - it.w / 2 * s + (it.r + 3) * s, dy = y;
          var nr = [{ t: c.name, f: muted ? MONOF : MONOB, c: muted ? COL.muted : colorOf(c.status) }], sr = hintRuns(c, SUBF), bx = dx + rd + 6, by = dy + 3;
          var bxs = [dotBox(dx, dy, rd), runsBox(nr, bx, by, 'left', fsN)];
          if (sr.length) bxs.push(runsBox(sr, bx, by + fsS + 3, 'left', fsS));
          var tc = { pri: muted ? 3 : 0.5, boxes: bxs, thing: true, key: it.key, x: x, y: y, dotX: dx, r: rd, kind: 'class', it: it,
            draw: function () { essDot(c, dx, dy, rd, muted ? 0.7 * a : a, muted); drawRuns(nr, bx, by, 'left', a * (muted ? 0.85 : 1)); if (sr.length) drawRuns(sr, bx, by + fsS + 3, 'left', a * (muted ? 0.8 : 1)); },
            hit: { t: 'class', cls: c, cx: dx, cy: dy, r: Math.max(rd + 12, 20), box: { x1: dx - rd - 4, x2: bxs[1].x2, y1: dy - Math.max(rd, 10), y2: dy + Math.max(rd, 10) + (sr.length ? fsS : 0) } } };
          pos[it.key] = tc; list.push(tc);
        }
      });
      d.chips.forEach(function (ch, i) {
        var x = X(ch.lx), y = Y(ch.ly), runs = [{ t: ch.label, f: '600 12px ' + SANS, c: /unchanged/.test(ch.label) ? COL.muted : COL.text }], pw = runsW(runs) + 26;
        list.push({ pri: 0.8 + i * 0.01, boxes: [{ x1: x - pw / 2, x2: x + pw / 2, y1: y - 15, y2: y + 15 }], thing: true, kind: 'chip',
          draw: function () { pill(x, y, pw, 30, /changed/.test(ch.label) ? 'rgba(255,216,102,0.8)' : 'rgba(157,184,217,0.5)', a); drawRuns(runs, x, y + 4, 'center', a); },
          hit: { t: 'chip', chip: ch, box: { x1: x - pw / 2 - 4, x2: x + pw / 2 + 4, y1: y - 21, y2: y + 21 } } });
      });
      // where dependencies leave the package: a short line and a name along the bottom edge; only changed ones unless all are shown
      var sty = H - 56, stubRuns = visibleStubs(d).map(function (st2) {
        var changed = st2.added + st2.removed > 0;
        return { st: st2, changed: changed, runs: [{ t: st2.label + ' ', f: '600 12px ' + SANS, c: COL.text }, { t: changed ? (st2.added ? '+' + st2.added : '') + (st2.removed ? (st2.added ? ' ' : '') + '-' + st2.removed : '') : String(st2.count), f: '600 12px ' + SANS, c: changed ? colorOf(st2.status) : COL.muted }] };
      }), droppedStubs = 0, used = 0;
      stubRuns.forEach(function (r) { r.w = runsW(r.runs); });
      var fitN = 0; while (fitN < stubRuns.length && used + stubRuns[fitN].w + 18 <= W - 24) { used += stubRuns[fitN].w + 18; fitN++; }
      droppedStubs += stubRuns.length - fitN; stubRuns = stubRuns.slice(0, fitN);
      var gapX = fitN ? (W - 24 - stubRuns.reduce(function (s2, r) { return s2 + r.w; }, 0)) / (fitN + 1) : 0, cursorX = 12 + gapX;
      stubRuns.forEach(function (r) {
        var st2 = r.st, changed = r.changed, runs = r.runs, tw = r.w, x = cursorX + tw / 2; cursorX += tw + gapX;
        list.push({ pri: 0.2, force: true, boxes: [{ x1: x - tw / 2 - 2, x2: x + tw / 2 + 2, y1: sty - 6, y2: sty + 28 }], thing: true, kind: 'stub',
          draw: function () { ctx.globalAlpha = 0.9 * a; ctx.strokeStyle = colorOf(changed ? st2.status : 'unchanged'); ctx.lineWidth = 2; ctx.setLineDash(st2.status === 'removed' ? [4, 4] : []); ctx.beginPath(); ctx.moveTo(x, sty - 6); ctx.lineTo(x, sty + 10); ctx.stroke(); ctx.setLineDash([]); ctx.globalAlpha = 1; drawRuns(runs, x, sty + 28, 'center', a); },
          hit: { t: 'stub', stub: st2, box: { x1: x - Math.max(40, tw / 2 + 6), x2: x + Math.max(40, tw / 2 + 6), y1: sty - 10, y2: sty + 34 } } });
      });
      var placed = [];
      placeThings(list, placed);
      // arrows between the placed children: only the ones this branch adds or removes unless all are shown
      labelSpecs = [];
      var drawn = [];
      d.links.forEach(function (l) {
        var A = pos[l.a.key], B = pos[l.b.key];
        if (!A || !B || !A.placed || !B.placed || !(l.changed || showAll)) return;
        var ca = { x: A.x, y: A.y }, cb = { x: B.x, y: B.y }, ctl = null;
        var lo = Math.min(A.it.line, B.it.line), hi = Math.max(A.it.line, B.it.line);
        if (hi - lo > 1) { // an arrow that skips rows bends to one side, clear of the packages in between
          var mids = d.items.filter(function (t) { return t.line > lo && t.line < hi; }), mx0 = (ca.x + cb.x) / 2, my0 = (ca.y + cb.y) / 2;
          var avg = mids.reduce(function (s2, t) { return s2 + X(t.lx); }, 0) / (mids.length || 1), sgn = avg > mx0 ? -1 : (avg < mx0 ? 1 : (A.it.key < B.it.key ? 1 : -1));
          var need = 44;
          mids.forEach(function (t) {
            var f = (Y(t.ly) - ca.y) / ((cb.y - ca.y) || 1), lineX = ca.x + (cb.x - ca.x) * f, edge = X(t.lx) + sgn * (t.w / 2 * s + 34);
            need = Math.max(need, sgn * (edge - lineX));
          });
          ctl = { x: mx0 + sgn * 2 * need, y: my0 };
        }
        var p1 = whereOnBox(A.it, ca.x, ca.y, ctl ? ctl.x : cb.x, ctl ? ctl.y : cb.y, s), p2 = whereOnBox(B.it, cb.x, cb.y, ctl ? ctl.x : ca.x, ctl ? ctl.y : ca.y, s);
        var status = l.changed ? l.status : 'unchanged';
        arrow(p1.x, p1.y, p2.x, p2.y, status, l.changed ? 0.95 * a : 0.4 * a, l.up, ctl && ctl.x, ctl && ctl.y);
        drawn.push({ l: l, p1: p1, p2: p2, ctl: ctl });
      });
      list.forEach(function (t) { if (t.placed) { t.draw(); if (record) { things++; hits.push(t.hit); } } });
      if (droppedStubs > 0) drawRuns([{ t: '+' + droppedStubs + ' more places', f: '11px ' + SANS, c: COL.muted }], W - 10, H - 8, 'right', a);
      // labels: real buttons laid over the picture, each at a free spot on its arrow
      var taken = placed.slice();
      drawn.forEach(function (e) {
        var w = e.l.label.length * 7 + 22, hgt = 28, spot = null, ts = [0.5, 0.38, 0.62, 0.28, 0.72, 0.2, 0.8];
        for (var q = 0; q < ts.length && !spot; q++) {
          var cx, cy;
          if (e.ctl) { var u = 1 - ts[q]; cx = u * u * e.p1.x + 2 * u * ts[q] * e.ctl.x + ts[q] * ts[q] * e.p2.x; cy = u * u * e.p1.y + 2 * u * ts[q] * e.ctl.y + ts[q] * ts[q] * e.p2.y; }
          else { cx = e.p1.x + (e.p2.x - e.p1.x) * ts[q]; cy = e.p1.y + (e.p2.y - e.p1.y) * ts[q]; }
          var box = { x1: cx - w / 2, x2: cx + w / 2, y1: cy - hgt / 2, y2: cy + hgt / 2 }, ok = true;
          for (var z = 0; z < taken.length; z++) if (overlaps(box, taken[z])) { ok = false; break; }
          if (ok) spot = { x: cx, y: cy, box: box };
        }
        if (!spot) { var mx = (e.p1.x + e.p2.x) / 2, my = (e.p1.y + e.p2.y) / 2; spot = { x: mx, y: my, box: { x1: mx - w / 2, x2: mx + w / 2, y1: my - hgt / 2, y2: my + hgt / 2 } }; }
        var dxs = Math.max(w / 2 + 4 - spot.x, 0) - Math.max(spot.x - (W - w / 2 - 4), 0); spot.x += dxs; spot.box = { x1: spot.box.x1 + dxs, x2: spot.box.x2 + dxs, y1: spot.box.y1, y2: spot.box.y2 };
        taken.push(spot.box);
        labelSpecs.push({ x: spot.x, y: spot.y, link: e.l });
      });
    }
    function changedCount(it) { return it.counts.added + it.counts.changed + it.counts.removed; }

    /* ---------- class level: the anatomy of a class ---------- */
    // Fields are squares, methods are circles, constructors have a ring, entry points are triangles, accessors are small.
    // Public members are solid, protected and package ones dimmer, private ones hollow. Colour is the change status.
    function memberPath(m, x, y) {
      ctx.beginPath();
      if (m.member === 'field') ctx.roundRect(x - 4.5, y - 4.5, 9, 9, 2);
      else if (m.kind === 'endpoint') { ctx.moveTo(x - 4, y - 5.5); ctx.lineTo(x + 5.5, y); ctx.lineTo(x - 4, y + 5.5); ctx.closePath(); }
      else ctx.arc(x, y, m.kind === 'accessor' ? 3.2 : m.kind === 'constructor' ? 5.5 : 4.5, 0, Math.PI * 2);
    }
    function drawMember(m, x, y, a) {
      var changed = m.status !== 'unchanged', col = changed ? colorOf(m.status) : COL.unchanged, hollow = m.status === 'removed' || m.visibility === 'private';
      var alpha = a * (m.visibility === 'protected' || m.visibility === 'package' ? 0.6 : 1);
      ctx.save(); ctx.globalAlpha = alpha; memberPath(m, x, y);
      if (hollow) { ctx.strokeStyle = col; ctx.lineWidth = 1.7; if (m.status === 'removed') ctx.setLineDash([2.5, 2.5]); ctx.stroke(); }
      else { ctx.fillStyle = col; ctx.shadowColor = col; ctx.shadowBlur = changed ? 8 : 0; ctx.fill(); ctx.shadowBlur = 0; }
      if (m.kind === 'constructor') { ctx.beginPath(); ctx.arc(x, y, 2.4, 0, Math.PI * 2); ctx.strokeStyle = hollow ? col : '#0d2b50'; ctx.lineWidth = 1.2; ctx.setLineDash([]); ctx.stroke(); }
      ctx.restore();
    }
    function clip(t, n) { return t.length > n ? t.slice(0, n - 3) + '...' : t; }
    function drawClass(st, d, M, a, record) {
      var s = M.s, c = st.cls, ctr = d.centre, cx = M.ox + s * ctr.lx, cy = M.oy + s * ctr.ly;
      function X(lx) { return M.ox + s * lx; } function Y(ly) { return M.oy + s * ly; }
      var fsN = clamp(12.5 * Math.min(s, 1.25), 10.5, 15), fsS = clamp(10.5 * Math.min(s, 1.25), 9.5, 12), MONOF = fsN + 'px ' + MONO, SUBF = fsS + 'px ' + SANS, CAPF = '600 ' + clamp(11.5 * Math.min(s, 1.25), 10.5, 13) + 'px ' + SANS;
      var rc = Math.max(10, ctr.r * s), things_ = [];
      // the class itself, top centre
      var nameRuns = [{ t: c.name, f: '600 ' + (fsN + 2) + 'px ' + MONO, c: colorOf(c.status) }], subRuns = hintRuns(c, SUBF);
      essDot(c, cx, cy, rc, a, false); ctx.globalAlpha = a; ctx.beginPath(); ctx.arc(cx, cy, rc + 4, 0, Math.PI * 2); ctx.strokeStyle = COL.text; ctx.lineWidth = 1.5; ctx.stroke(); ctx.globalAlpha = 1;
      drawRuns(nameRuns, cx, cy - rc - 12, 'center', a); drawRuns(subRuns, cx, cy + rc + 20, 'center', a);
      if (record) { things++; hits.push({ t: 'class', cls: c, cx: cx, cy: cy, r: Math.max(rc + 10, 22) }); }
      // column headers
      d.headers.forEach(function (h) {
        if (!h.count) return;
        drawRuns([{ t: h.text, f: CAPF, c: COL.text }, { t: '  ' + h.count, f: SUBF, c: COL.muted }], X(h.lx), Y(h.ly), 'left', a * 0.9);
      });
      // groups of members
      d.groups.forEach(function (g) {
        drawRuns([{ t: g.title, f: CAPF, c: COL.muted }, { t: '  ' + g.total + (g.onLinkCount ? ', ' + g.onLinkCount + ' on links' : ''), f: SUBF, c: COL.muted }], X(g.lx), Y(g.ly), 'left', a);
        g.shown.forEach(function (m) {
          var x = X(m.lx) + 6, y = Y(m.ly), changed = m.status !== 'unchanged';
          drawMember(m, x, y, a);
          var label = clip(m.member === 'method' ? d.labels.get(m) : m.name, 34), runs = [{ t: label, f: changed ? '600 ' + MONOF : MONOF, c: changed ? colorOf(m.status) : m.visibility === 'private' ? COL.muted : COL.text }];
          var sub = m.member === 'field' ? ': ' + clip(m.type, Math.max(5, 34 - label.length)) : m.annotations.length ? '  ' + GM.annotation(m.annotations[0]) : '';
          if (m.static) sub += '  static'; if (m.abstract) sub += '  abstract';
          if (sub) runs.push({ t: sub, f: SUBF, c: COL.muted });
          drawRuns(runs, x + 11, y + 4, 'left', a);
          if (record) things++;
        });
        if (g.chip) {
          var ch = g.chip, px = X(ch.lx) + ch.w * s / 2 * 0 + 0, pw = ch.w, py = Y(ch.ly);
          var ph = clamp(26 * s, 20, 26); pill(px + pw / 2, py, pw, ph, 'rgba(157,184,217,0.55)', a); drawRuns([{ t: ch.label, f: '600 12px ' + SANS, c: COL.text }], px + pw / 2, py + 4, 'center', a);
          if (record) { things++; hits.push({ t: 'chip', chip: ch, box: { x1: px - 4, x2: px + pw + 4, y1: py - 17, y2: py + 17 } }); }
        }
      });
      // classes in groups by nature: what the class calls, is made of, reads, is a kind of, and the same coming in
      d.linkGroups.forEach(function (g) {
        drawRuns([{ t: g.title, f: CAPF, c: g.nature === 'calls' ? COL.text : COL.muted }, { t: '  ' + g.total, f: SUBF, c: COL.muted }], X(g.lx), Y(g.ly), 'left', a);
        g.shown.forEach(function (e) {
          var x = X(e.lx) + 6, y = Y(e.ly), rs = Math.max(4.5, e.r * s * 0.9), changedL = e.status !== 'unchanged', cc = e.cls.status !== 'unchanged';
          var muted = !changedL && !cc, col = e.status === 'removed' ? colorOf('removed') : changedL ? colorOf(e.status) : cc ? colorOf(e.cls.status) : COL.muted;
          essDot(e.cls, x, y, rs, muted ? 0.75 * a : a, muted);
          drawRuns([{ t: clip(e.cls.name, 30), f: changedL || cc ? '600 ' + MONOF : MONOF, c: muted ? COL.text : col }], x + rs + 8, y + 4, 'left', a * (muted ? 0.9 : 1));
          var sub = [];
          if ((e.nature === 'calls' || e.nature === 'reads') && e.calls.length) {
            e.calls.slice(0, 3).forEach(function (cl, i) { sub.push({ t: (i ? ', ' : '') + cl.method + '()', f: SUBF, c: cl.status === 'unchanged' ? COL.muted : colorOf(cl.status) }); });
            if (e.calls.length > 3) sub.push({ t: ', +' + (e.calls.length - 3), f: SUBF, c: COL.muted });
          } else {
            var txt = e.nature === 'made-of' && e.via.length ? 'field ' + e.via.map(function (f) { return f.name; }).join(', ') : e.relations.slice(0, 3).join(' / ');
            if (e.nature === 'made-of' && e.calls.length) txt += '  reads ' + e.calls.slice(0, 2).map(function (cl) { return cl.method + '()'; }).join(', ') + (e.calls.length > 2 ? ', +' + (e.calls.length - 2) : '');
            if (e.neverCalled) txt += '  held, never called';
            sub.push({ t: clip(txt, 46), f: 'italic ' + SUBF, c: changedL ? colorOf(e.status) : COL.muted });
          }
          drawRuns(sub, x + rs + 8, y + fsS + 7, 'left', a * (muted ? 0.9 : 1));
          if (record) { things++; hits.push({ t: 'class', cls: e.cls, cx: x, cy: y, r: 24, box: { x1: x - 10, x2: x + 230 * s, y1: y - 12, y2: y + fsS + 12 } }); }
        });
        if (g.chip) {
          var ch = g.chip, px = X(ch.lx), py = Y(ch.ly), pw = ch.w, ph = clamp(26 * s, 20, 26);
          pill(px + pw / 2, py, pw, ph, 'rgba(157,184,217,0.55)', a); drawRuns([{ t: ch.label, f: '600 12px ' + SANS, c: COL.text }], px + pw / 2, py + 4, 'center', a);
          if (record) { things++; hits.push({ t: 'chip', chip: ch, box: { x1: px - 4, x2: px + pw + 4, y1: py - 17, y2: py + 17 } }); }
        }
      });
    }

    function drawState(st, a, record) {
      var d = dataOf(st), M = fit(st, d);
      if (st.cls) drawClass(st, d, M, a, record); else if (big) drawBig(st, d, M, a, record); else drawPackage(st, d, M, a, record);
    }

    /* ---------- frame ---------- */
    function measure() {
      var w = canvas.clientWidth, h = canvas.clientHeight;
      if (!w || !h) return false;
      var d = Math.min(window.devicePixelRatio || 1, 2);
      if (w !== W || h !== H || d !== dpr) { W = w; H = h; dpr = d; canvas.width = Math.round(W * dpr); canvas.height = Math.round(H * dpr); dirty = true; fitHeight(); }
      return true;
    }
    // labels of the arrows are real buttons laid over the canvas
    var pool = [], wrap = canvas.parentNode;
    function syncLabels(show) {
      var specs = show ? labelSpecs : [], i;
      for (i = 0; i < specs.length; i++) {
        var sp = specs[i], bt = pool[i];
        if (!bt) {
          bt = pool[i] = document.createElement('button'); bt.type = 'button'; bt.className = 'dep-label';
          bt.addEventListener('click', function (ev) { ev.stopPropagation(); if (this._link && opts.onArrow) opts.onArrow(this._link); });
          wrap.appendChild(bt);
        }
        bt._link = sp.link; bt.style.display = ''; bt.style.left = sp.x + 'px'; bt.style.top = sp.y + 'px';
        var cls = 'dep-label ' + (sp.link.changed ? 's-' + sp.link.status : 's-unchanged') + (sp.link.up ? ' up' : '');
        if (bt.className !== cls) bt.className = cls;
        var txt = sp.link.label, nm = sp.link.fromName + ' to ' + sp.link.toName + ': ' + txt;
        if (bt.textContent !== txt) bt.textContent = txt;
        bt.setAttribute('aria-label', 'Show the dependencies behind the arrow from ' + sp.link.fromName + ' to ' + sp.link.toName + ': ' + txt);
      }
      for (; i < pool.length; i++) pool[i].style.display = 'none';
    }
    function setShowAll(on) { showAll = !!on; dirty = true; fitHeight(); }
    function openArrow(from, to) {
      var d = cur.cls || big ? null : GM.packageView(idx, cur.pkg, { portrait: isPortrait() });
      if (!d) return false;
      for (var i = 0; i < d.links.length; i++) {
        var l = d.links[i], names = function (it) { return [GM.itemName(it), it.kind === 'town' ? it.leaf.name : it.cls.name]; };
        if (names(l.a).indexOf(from) >= 0 && names(l.b).indexOf(to) >= 0) { if (opts.onArrow) opts.onArrow(l); return true; }
      }
      return false;
    }
    function frame(now) {
      if (dead) return;
      raf = requestAnimationFrame(frame);
      if (!measure()) return;
      if (!dirty && !trans) return;
      dirty = false; hits = []; things = 0; labelSpecs = [];
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0); ctx.clearRect(0, 0, W, H); ctx.lineCap = 'round';
      if (trans) {
        var t = clamp((now - trans.t0) / DURATION, 0, 1), e = ease(t);
        var an = trans.anchor || { x: W / 2, y: H / 2 }, going = trans.kind === 'in' ? e : 1 - e;
        if (trans.kind === 'fade') {
          drawState(trans.from, 1 - e, false); drawState(trans.to, e, false);
        } else {
          // the outer level grows away from the tapped blob while the inner level grows out of it
          var outer = trans.kind === 'in' ? trans.from : trans.to, inner = trans.kind === 'in' ? trans.to : trans.from, u = going;
          ctx.save(); ctx.translate(an.x, an.y); ctx.scale(1 + 2.2 * u, 1 + 2.2 * u); ctx.translate(-an.x, -an.y); drawState(outer, 1 - u, false); ctx.restore();
          var ax = an.x + (W / 2 - an.x) * u, ay = an.y + (H / 2 - an.y) * u, k = 0.25 + 0.75 * u;
          ctx.save(); ctx.translate(ax, ay); ctx.scale(k, k); ctx.translate(-W / 2, -H / 2); drawState(inner, u, false); ctx.restore();
        }
        syncLabels(false);
        if (t >= 1) { trans = null; dirty = true; }
        else dirty = true;
        return;
      }
      drawState(cur, 1, true);
      syncLabels(!cur.cls && !big);
      try { canvas.setAttribute('data-things', String(things)); } catch (err) { /* attribute is only for checks */ }
    }

    function onClick(e) {
      if (trans) return;
      var r = canvas.getBoundingClientRect(), px = e.clientX - r.left, py = e.clientY - r.top;
      for (var i = hits.length - 1; i >= 0; i--) {
        var h = hits[i], inside = h.box ? px >= h.box.x1 && px <= h.box.x2 && py >= h.box.y1 && py <= h.box.y2 : false;
        if (!inside && h.cx != null) inside = Math.hypot(px - h.cx, py - h.cy) <= h.r;
        if (!inside) continue;
        if (h.t === 'bigclass') { if (focusCls === h.cls) { setFocus(null); selectClass(h.cls); } else setFocus(h.cls); }
        else if (h.t === 'town') goPackage(h.pkg);
        else if (h.t === 'class') { if (cur.cls === h.cls) clearSelection(); else selectClass(h.cls); }
        else if (h.t === 'stub') { if (h.stub.pkg) goPackage(GM.unit(h.stub.pkg).leaf); else selectClass(h.stub.cls); }
        else if (h.t === 'chip' && opts.onChip) opts.onChip(h.chip);
        return;
      }
      if (big && focusCls) { setFocus(null); return; }
      up();
    }
    canvas.style.touchAction = 'pan-y';
    canvas.addEventListener('click', onClick);
    var onResize = function () { dirty = true; };
    window.addEventListener('resize', onResize);
    if (document.fonts && document.fonts.ready) document.fonts.ready.then(function () { dirty = true; });
    raf = requestAnimationFrame(frame);
    emit();

    return {
      setBig: setBig, get big() { return big; }, setShowData: setShowData, get showData() { return showData; }, focusClass: focusClass, get focusCls() { return focusCls; }, setShowAll: setShowAll, get showAll() { return showAll; }, openArrow: openArrow, goPackage: goPackage, selectClass: selectClass, clearSelection: clearSelection, up: up,
      get pkg() { return cur.pkg; }, get selected() { return cur.cls; }, get things() { return things; },
      destroy: function () { dead = true; cancelAnimationFrame(raf); window.removeEventListener('resize', onResize); canvas.removeEventListener('click', onClick); }
    };
  }

  window.GraphView = { create: create, colors: COL };
})();
