/* Pure graph functions for the package-tree viewer (graph format version 3 or 4): indexing, the package tree,
   what to show for one package, layout, sentences. No DOM. Loads as a classic script (window.GraphModel) or from Node. */
(function (root, factory) {
  var api = factory();
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.GraphModel = api;
})(typeof self !== 'undefined' ? self : this, function () {
  'use strict';

  var BUDGET = 12;            // children drawn at once; the rest go into chips
  var MAX_STUBS = 8;          // destinations drawn in the bottom strip
  var ESS_NEIGHBOURS = 8;
  var CHAR_W = 7.2;           // estimated width of one monospace character
  var RELATIONS = ['extends', 'implements', 'holds', 'takes', 'returns', 'throws', 'calls', 'requests', 'creates', 'renders', 'annotated', 'references'];
  var PHRASES = { // [outgoing, incoming]
    extends: ['extends', 'extended by'], implements: ['implements', 'implemented by'], holds: ['holds', 'held by'],
    takes: ['takes', 'taken by'], returns: ['returns', 'returned by'], throws: ['throws', 'thrown by'], creates: ['creates', 'created by'],
    calls: ['calls', 'called by'], annotated: ['annotated with', 'annotates'], references: ['mentions', 'mentioned by'], depends: ['depends on', 'needed by'],
    requests: ['sends requests to', 'serves requests from'], renders: ['shows', 'shown by']
  };
  var VIS_ORDER = { 'public': 0, protected: 1, 'package': 2, 'private': 3 };
  // sibling packages named like these are laid out in request-flow order, left to right (or top to bottom)
  var FLOW = [['presentation', 'api', 'web', 'rest', 'controller', 'controllers', 'ui'], ['application', 'service', 'services', 'usecase', 'usecases', 'app'],
    ['domain', 'model', 'models', 'entity', 'entities'], ['infrastructure', 'persistence', 'repository', 'repositories', 'adapter', 'adapters', 'db']];

  function hashSeed(str) {
    var h = 2166136261;
    for (var i = 0; i < str.length; i++) { h ^= str.charCodeAt(i); h = Math.imul(h, 16777619); }
    return h >>> 0;
  }
  function jit(str) { return (hashSeed(str) % 1000) / 1000; }
  function count(n, one, many) { return n + ' ' + (n === 1 ? one : many || one + 's'); }
  // The words for what the graph holds: Java has classes in packages, Rust types in modules (set by indexGraph).
  var JAVA_NOUNS = { cls: 'class', clss: 'classes', pkg: 'package', data: 'data class', datas: 'data classes' };
  var RUST_NOUNS = { cls: 'type', clss: 'types', pkg: 'module', data: 'data type', datas: 'data types' };
  var NOUN = JAVA_NOUNS;
  function byName(a, b) { return a.name < b.name ? -1 : a.name > b.name ? 1 : 0; }
  // "A", "A and B", "A, B and C", "A, B, C and 2 more"
  function listNames(names, max) {
    max = max || 3;
    var n = names.length;
    if (n === 0) return '';
    if (n === 1) return names[0];
    if (n <= max) return names.slice(0, -1).join(', ') + ' and ' + names[n - 1];
    return names.slice(0, max).join(', ') + ' and ' + (n - max) + ' more';
  }

  /* ---------- indexing ---------- */

  var FIELD_KINDS = ['dependency', 'component', 'state', 'constant', 'event'];
  var METHOD_KINDS = ['constructor', 'endpoint', 'accessor', 'override', 'factory', 'helper', 'operation'];
  function normaliseClass(c) {
    c.type = ['class', 'interface', 'enum', 'record', 'annotation', 'module', 'component', 'store', 'composable'].indexOf(c.type) >= 0 ? c.type : 'class';
    c.abstract = c.abstract === true;
    c.annotations = Array.isArray(c.annotations) ? c.annotations : [];
    c.role = typeof c.role === 'string' ? c.role : '';
    c.summary = typeof c.summary === 'string' ? c.summary : '';
    c.lines = +c.lines || 0; c.linesAdded = +c.linesAdded || 0; c.linesRemoved = +c.linesRemoved || 0;
    c.status = c.status || 'unchanged';
    // members: a missing kind reads as "state" for a field and "operation" (or "constructor") for a method
    c.fields = (Array.isArray(c.fields) ? c.fields : []).map(function (f) {
      return { name: f.name || '', type: f.type || '', kind: FIELD_KINDS.indexOf(f.kind) >= 0 ? f.kind : 'state', visibility: VIS_ORDER[f.visibility] != null ? f.visibility : 'private',
        'static': !!f['static'], 'final': !!f['final'], annotations: Array.isArray(f.annotations) ? f.annotations : [], status: f.status || 'unchanged', member: 'field' };
    });
    c.methods = (Array.isArray(c.methods) ? c.methods : []).map(function (m) {
      var isCtor = m.constructor === true;
      return { name: m.name || '', signature: m.signature || (m.name || '') + '()', kind: isCtor ? 'constructor' : METHOD_KINDS.indexOf(m.kind) >= 0 ? m.kind : 'operation',
        visibility: VIS_ORDER[m.visibility] != null ? m.visibility : 'package', 'static': !!m['static'], constructor: isCtor, 'abstract': m['abstract'] === true,
        annotations: Array.isArray(m.annotations) ? m.annotations : [], line: +m.line || 0, lines: +m.lines || 0, status: m.status || 'unchanged', member: 'method' };
    });
    return c;
  }
  function kindOf(c) { return c.type !== 'class' ? c.type : c.abstract ? 'abstract' : 'class'; }
  // the word for a class's type in its own language: a Rust class is a struct, an interface a trait
  function typeWord(c) { return NOUN === RUST_NOUNS ? ({ 'class': 'struct', record: 'struct', 'interface': 'trait' })[c.type] || c.type : c.type; }

  function indexGraph(graph) {
    // Version 4 only adds fields (method complexity, calls in loops) that this viewer does not need.
    if (!graph || (graph.version !== 3 && graph.version !== 4)) {
      throw new Error('This viewer reads graph files of version 3 or 4, but this file is version ' + (graph && graph.version != null ? graph.version : 'unknown') + '.');
    }
    var nodes = graph.nodes || [], links = graph.links || [];
    var idx = { graph: graph, packages: [], pkgById: {}, classes: [], clsById: {}, libs: [], classLinks: [], linksOf: {}, root: null,
      overlaps: graph.overlaps || [], summary: null, cache: {} };
    var i, n;
    for (i = 0; i < nodes.length; i++) {
      n = nodes[i];
      if (!n || !n.id) continue;
      if (n.kind === 'package') { n.children = []; n.classes = []; n.parentPkg = null; n.n = 0; n.counts = { added: 0, changed: 0, removed: 0, unchanged: 0 }; n.summary = n.summary || ''; idx.packages.push(n); idx.pkgById[n.id] = n; }
    }
    idx.packages.forEach(function (p) {
      var par = p.parent ? idx.pkgById[p.parent] : null;
      if (par) { p.parentPkg = par; par.children.push(p); } else if (!idx.root) idx.root = p;
    });
    if (!idx.root) { idx.root = { id: 'pkg:', kind: 'package', name: '(root)', status: 'unchanged', parent: null, summary: '', children: [], classes: [], parentPkg: null, n: 0, counts: { added: 0, changed: 0, removed: 0, unchanged: 0 } }; idx.packages.push(idx.root); idx.pkgById[idx.root.id] = idx.root; }
    idx.packages.forEach(function (p) { if (!p.parentPkg && p !== idx.root) { p.parentPkg = idx.root; idx.root.children.push(p); } });
    for (i = 0; i < nodes.length; i++) {
      n = nodes[i];
      if (!n || !n.id) continue;
      if (n.kind === 'class') {
        normaliseClass(n);
        n.pkg = idx.pkgById[n.parent] || idx.root;
        n.pkg.classes.push(n); n.fanIn = 0;
        idx.classes.push(n); idx.clsById[n.id] = n; idx.linksOf[n.id] = { out: [], 'in': [] };
        for (var p = n.pkg; p; p = p.parentPkg) { p.n++; p.counts[n.status]++; }
      } else if (n.kind === 'library') idx.libs.push(n);
    }
    idx.packages.forEach(function (p) { p.children.sort(byName); p.classes.sort(byName); });
    idx.rust = idx.classes.some(function (c) { return /\.rs$/.test(c.file || ''); });
    NOUN = idx.rust ? RUST_NOUNS : JAVA_NOUNS;
    for (i = 0; i < links.length; i++) {
      var L = links[i], a = idx.clsById[L.from], b = idx.clsById[L.to];
      if (!a || !b || L.kind === 'uses') continue;
      var cl = { from: L.from, to: L.to, kind: 'depends', status: L.status || 'unchanged', a: a, b: b,
        relations: Array.isArray(L.relations) ? L.relations.filter(function (r) { return RELATIONS.indexOf(r) >= 0; }) : [],
        calls: Array.isArray(L.calls) ? L.calls.filter(function (x) { return x && x.method; }).map(function (x) { return { method: x.method, status: x.status || 'unchanged' }; }) : [] };
      cl.nature = nature(cl.relations, b);
      idx.classLinks.push(cl); idx.linksOf[a.id].out.push(cl); idx.linksOf[b.id]['in'].push(cl);
      if (a !== b) b.fanIn++;
    }
    idx.summary = summarize(idx);
    return idx;
  }

  function summarize(idx) {
    var s = { packages: idx.packages.length, classes: idx.classes.length, libraries: idx.libs.length, classesAdded: 0, classesChanged: 0, classesRemoved: 0, linksAdded: 0, linksRemoved: 0 };
    idx.classes.forEach(function (c) { if (c.status === 'added') s.classesAdded++; else if (c.status === 'changed') s.classesChanged++; else if (c.status === 'removed') s.classesRemoved++; });
    idx.classLinks.forEach(function (l) { if (l.status === 'added') s.linksAdded++; else if (l.status === 'removed') s.linksRemoved++; });
    return s;
  }
  function hasChanges(idx) {
    if (idx.cache.changes == null) idx.cache.changes = idx.classes.some(function (c) { return c.status !== 'unchanged'; }) || idx.classLinks.some(function (l) { return l.status !== 'unchanged'; });
    return idx.cache.changes;
  }

  /* ---------- the package tree: chains, labels, navigation ---------- */

  // a package with one child package and no classes of its own is shown merged with that child
  function mergeable(p) { return p.children.length === 1 && p.classes.length === 0; }
  // { leaf, label }: the package a tap on p leads to, and its display name ("infrastructure.persistence")
  function unit(p) {
    var q = p, names = [p.name];
    while (mergeable(q)) { q = q.children[0]; names.push(q.name); }
    return { leaf: q, label: names.join('.') };
  }
  function unitHead(p) { while (p.parentPkg && mergeable(p.parentPkg)) p = p.parentPkg; return p; }
  function startPackage(idx) { return unit(idx.root).leaf; }
  function pathTo(p) { var path = []; for (; p; p = p.parentPkg) path.unshift(p); return path; }
  // the name of a package relative to the root ("action.application"); the root keeps its full name
  function relName(idx, p) {
    if (p === idx.root) return p.name;
    var rid = idx.root.id.length > 4 ? idx.root.id.length + 1 : 4;
    return p.id.slice(rid);
  }
  function fullName(p) { return p.id.slice(4); }
  // buttons from the start screen down to q: [{ pkg, label }]
  function crumbs(idx, q) {
    var out = [];
    pathTo(q).forEach(function (p) { if (p === unitHead(p)) { var u = unit(p); out.push({ pkg: u.leaf, label: u.label }); } });
    return out;
  }
  function inside(c, q) { for (var p = c.pkg; p; p = p.parentPkg) if (p === q) return true; return false; }
  // #pkg-<full or root-relative name> or #class-<simple name>: { pkg, cls } or null
  function navTarget(idx, hash) {
    // #pkg-<name>&dep-<from>-<to> opens an arrow of that package; #dep-<from>-<to> one of the start screen
    var dep = null, parts = /^(#[^&]*)&dep-([^-]*)-(.*)$/.exec(hash || '');
    function dec(s) { try { return decodeURIComponent(s); } catch (e) { return s; } }
    if (parts) { hash = parts[1]; dep = { from: dec(parts[2]), to: dec(parts[3]) }; }
    else { var d2 = /^#dep-([^-]*)-(.*)$/.exec(hash || ''); if (d2) return { pkg: startPackage(idx), cls: null, dep: { from: dec(d2[1]), to: dec(d2[2]) } }; }
    var m = /^#(pkg|class)-(.*)$/.exec(hash || '');
    if (!m) return null;
    var name; try { name = decodeURIComponent(m[2]); } catch (e) { name = m[2]; }
    if (m[1] === 'class') {
      for (var i = 0; i < idx.classes.length; i++) if (idx.classes[i].name === name) return { pkg: idx.classes[i].pkg, cls: idx.classes[i] };
      return null;
    }
    var p = idx.pkgById['pkg:' + name] || (name === '' ? idx.root : null);
    if (!p) { var rn = idx.root.id.slice(4); p = idx.pkgById['pkg:' + (rn ? rn + '.' : '') + name]; }
    return p ? { pkg: unit(p).leaf, cls: null, dep: dep } : null;
  }
  // the package tree for an outline: [{ pkg, leaf, label, counts, n, children }]
  function outline(idx, p) {
    p = p || idx.root;
    var u = unit(p);
    return { pkg: p, leaf: u.leaf, label: p === idx.root ? idx.root.name : u.label, counts: p.counts, n: p.n, status: p.status,
      children: u.leaf.children.map(function (c) { return outline(idx, c); }) };
  }

  /* ---------- what to show for one package ---------- */

  function changedLinkCount(idx, c) {
    var lo = idx.linksOf[c.id], k = 0;
    lo.out.forEach(function (l) { if (l.status !== 'unchanged') k++; });
    lo['in'].forEach(function (l) { if (l.status !== 'unchanged') k++; });
    return k;
  }
  function changeScore(c) {
    var s = c.linesAdded + c.linesRemoved;
    return s || (c.status === 'added' || c.status === 'removed' ? c.lines : 0);
  }
  function changedCount(counts) { return counts.added + counts.changed + counts.removed; }

  // the child of q (a package head or a class of q) that contains class c, or null when c is outside q
  function childOf(c, q) {
    if (c.pkg === q) return c;
    for (var p = c.pkg; p; p = p.parentPkg) if (p.parentPkg === q) return p;
    return null;
  }
  function flowRank(name) {
    var w = name.toLowerCase();
    for (var i = 0; i < FLOW.length; i++) if (FLOW[i].indexOf(w) >= 0) return i;
    return -1;
  }
  function townLabel(p) { return unit(p).label; }

  /* Where a dependency leaving q goes: the nearest thing outside q that is a sibling of q or of one of its ancestors.
     Returns [{ key, pkg|cls, label, count, out, in, added, removed, status }], most changed first. */
  function destinations(idx, q) {
    var key = 'dest:' + q.id;
    if (idx.cache[key]) return idx.cache[key];
    var anc = {}; pathTo(q).forEach(function (p) { anc[p.id] = true; });
    var map = {}, list = [];
    idx.classLinks.forEach(function (l) {
      var ia = inside(l.a, q), ib = inside(l.b, q);
      if (ia === ib) return;
      var z = ia ? l.b : l.a, prev = null, p = z.pkg;
      while (p && !anc[p.id]) { prev = p; p = p.parentPkg; }
      var dest = prev ? { pkg: prev, label: townLabel(prev), key: prev.id } : { cls: z, label: z.name, key: z.id };
      var e = map[dest.key];
      if (!e) { e = map[dest.key] = { key: dest.key, pkg: dest.pkg || null, cls: dest.cls || null, label: dest.label, count: 0, out: 0, 'in': 0, added: 0, removed: 0, status: 'unchanged' }; list.push(e); }
      e.count++; if (ia) e.out++; else e['in']++;
      if (l.status === 'added') e.added++; else if (l.status === 'removed') e.removed++;
    });
    list.forEach(function (e) { e.status = e.added + e.removed === 0 ? 'unchanged' : e.added >= e.removed ? 'added' : 'removed'; });
    list.sort(function (a, b) { return (b.added + b.removed > 0) - (a.added + a.removed > 0) || b.count - a.count || (a.label < b.label ? -1 : 1); });
    return (idx.cache[key] = list);
  }

  function townItem(p) {
    var u = unit(p), leaf = u.leaf;
    return { kind: 'town', key: p.id, pkg: p, leaf: leaf, label: u.label, n: p.n, counts: p.counts, status: p.status, summary: leaf.summary || p.summary || '' };
  }
  function itemChange(it) { return it.kind === 'town' ? changedCount(it.counts) : (it.cls.status !== 'unchanged' ? 1 : 0); }
  function itemScore(idx, it) {
    if (it.kind === 'town') return (changedCount(it.counts) ? 1e6 + changedCount(it.counts) * 100 : 0) + it.n;
    var c = it.cls;
    return (c.status !== 'unchanged' ? 1e6 + changeScore(c) + 12 * changedLinkCount(idx, c) : 0) + c.fanIn * 10 + c.lines / 1000;
  }
  function pluralRole(role, n) { return n === 1 ? role : role + 's'; }

  /* Everything to draw for package q: its child towns and classes (at most BUDGET, changed ones first), chips for
     the rest, the links among the children, and the stubs for dependencies that leave q. */
  function packageView(idx, q, opts) {
    opts = opts || {};
    var portrait = !!opts.portrait, key = 'view:' + q.id + (portrait ? 'p' : 'l');
    if (idx.cache[key]) return idx.cache[key];
    var items = q.children.map(townItem).concat(q.classes.map(function (c) { return { kind: 'class', key: c.id, cls: c }; }));
    var ranked = items.slice().sort(function (a, b) { return itemScore(idx, b) - itemScore(idx, a) || (a.key < b.key ? -1 : 1); });
    var shown = items.length <= BUDGET ? items.slice() : ranked.slice(0, BUDGET);
    var rest = items.length <= BUDGET ? [] : ranked.slice(BUDGET);
    var shownKey = {}; shown.forEach(function (it) { shownKey[it.key] = it; });
    var chips = [];
    var restTowns = rest.filter(function (r) { return r.kind === 'town'; }), restCls = rest.filter(function (r) { return r.kind === 'class'; }).map(function (r) { return r.cls; });
    function changedSuffix(list) { var k = list.filter(function (c) { return c.status !== 'unchanged'; }).length; return k ? ', ' + k + ' changed' : ''; }
    if (restTowns.length) {
      var tc = restTowns.reduce(function (s, t) { return s + (changedCount(t.counts) ? 1 : 0); }, 0);
      chips.push({ kind: 'towns', label: restTowns.length + ' more package' + (restTowns.length === 1 ? '' : 's') + (tc ? ', ' + tc + ' changed' : ''), items: restTowns.map(function (t) { return { pkg: t.leaf, label: t.label, counts: t.counts }; }) });
    }
    if (restCls.length) {
      var roles = {}; restCls.forEach(function (c) { if (c.role) roles[c.role] = (roles[c.role] || 0) + 1; });
      var top = Object.keys(roles).sort(function (a, b) { return roles[b] - roles[a] || (a < b ? -1 : 1); })[0];
      if (top && roles[top] >= 3 && roles[top] * 2 > restCls.length) {
        var dom = restCls.filter(function (c) { return c.role === top; }), others = restCls.filter(function (c) { return c.role !== top; });
        chips.push({ kind: 'classes', label: count(dom.length, top, pluralRole(top, 2)) + changedSuffix(dom), classes: dom });
        if (others.length) chips.push({ kind: 'classes', label: others.length + (others.every(function (c) { return c.status === 'unchanged'; }) ? ' unchanged' : ' more') + ' ' + (others.length === 1 ? NOUN.cls : NOUN.clss) + changedSuffix(others), classes: others });
      } else {
        chips.push({ kind: 'classes', label: restCls.length + (restCls.every(function (c) { return c.status === 'unchanged'; }) ? ' unchanged' : ' more') + ' ' + (restCls.length === 1 ? NOUN.cls : NOUN.clss) + changedSuffix(restCls), classes: restCls });
      }
    }
    // links among the children on screen
    var map = {}, links = [];
    idx.classLinks.forEach(function (l) {
      var ca = childOf(l.a, q), cb = childOf(l.b, q);
      if (!ca || !cb || ca === cb) return;
      var ka = ca.id, kb = cb.id, ia = shownKey[ka], ib = shownKey[kb];
      if (!ia || !ib) return;
      var k = ka + '>' + kb, e = map[k];
      if (!e) { e = map[k] = { a: ia, b: ib, count: 0, added: 0, removed: 0, unchanged: 0, relations: [], status: 'unchanged', nature: 'other', raw: [] }; links.push(e); }
      e.count++; e.raw.push(l);
      if (NATURE_ROW[l.nature][6] < NATURE_ROW[e.nature][6]) e.nature = l.nature;
      if (l.status === 'added') e.added++; else if (l.status === 'removed') e.removed++; else e.unchanged++;
      l.relations.forEach(function (r) { if (e.relations.indexOf(r) < 0) e.relations.push(r); });
    });
    links.forEach(function (e) {
      e.relations.sort(function (a, b) { return RELATIONS.indexOf(a) - RELATIONS.indexOf(b); });
      e.status = e.added + e.removed === 0 ? 'unchanged' : e.added >= e.removed ? 'added' : 'removed';
      e.changed = e.added + e.removed > 0; e.label = arrowLabel(e); e.fromName = itemName(e.a); e.toName = itemName(e.b);
    });
    var dests = destinations(idx, q);
    var stubs = dests.slice(0, MAX_STUBS), moreStubs = dests.length - stubs.length;
    layoutItems(shown, chips, links, portrait);
    var out = { pkg: q, items: shown, chips: chips, links: links, stubs: stubs, moreStubs: moreStubs, hasUp: links.some(function (l) { return l.up; }), layout: shown.layout, sentence: packageSentence(idx, q) };
    return (idx.cache[key] = out);
  }

  /* ---------- layout ---------- */

  function sizeItem(it) {
    if (it.kind === 'town') {
      it.r = Math.max(30, Math.min(46, 26 + 3 * Math.sqrt(it.n)));
      var lines = [it.label, countLine(it).map(function (p) { return p.t; }).join('')], w = 0;
      lines.forEach(function (s) { w = Math.max(w, s.length * 7); });
      it.w = Math.max(2 * it.r, Math.ceil(w) + 20); it.h = 2 * it.r + (it.summary ? 18 : 0);
    } else {
      var c = it.cls, ch = c.status !== 'unchanged';
      it.r = ch ? Math.min(22, 5 + 1.6 * Math.sqrt(changeScore(c))) : 5;
      var textW = Math.max(c.name.length * CHAR_W, (c.role || '').length * 5.8, hintText(c).length * 6.5);
      it.w = Math.ceil(2 * it.r + 14 + textW); it.h = Math.max(2 * it.r, 32) + 12;
    }
  }
  function hintText(c) { return c.status === 'added' ? 'new' : c.status === 'removed' ? 'removed' : c.status === 'changed' ? '+' + c.linesAdded + ' -' + c.linesRemoved : ''; }
  // "14 classes, 3 changed, 1 new" as [{ t, status }]
  function countLine(it) {
    var parts = [{ t: count(it.n, NOUN.cls, NOUN.clss), status: 'unchanged' }];
    if (it.counts.changed) parts.push({ t: ', ' + it.counts.changed + ' changed', status: 'changed' });
    if (it.counts.added) parts.push({ t: ', ' + it.counts.added + ' new', status: 'added' });
    if (it.counts.removed) parts.push({ t: ', ' + it.counts.removed + ' removed', status: 'removed' });
    return parts;
  }

  /* Layering: a package sits above the packages it depends on. Every dependency among the children takes part, unchanged
     ones included. Dependencies are accepted strongest first; one that would close a cycle is dropped for layout only
     (it is then an "up" arrow, against the flow). Layer = the longest chain of accepted dependencies above it, so things
     nothing here depends on are at the top. Returns { layer: {key: n}, up: {'a>b': true} }. */
  function layering(items, links) {
    var keys = items.map(function (t) { return t.key; }).sort(), out = {}, indeg = {}, layer = {}, up = {};
    keys.forEach(function (k) { out[k] = []; indeg[k] = 0; layer[k] = 0; });
    var edges = links.map(function (l) { return { a: l.a.key, b: l.b.key, w: l.count }; })
      .sort(function (x, y) { return y.w - x.w || (x.a + '>' + x.b < y.a + '>' + y.b ? -1 : 1); });
    function reaches(from, to) {
      var seen = {}, stack = [from];
      while (stack.length) { var k = stack.pop(); if (k === to) return true; if (seen[k]) continue; seen[k] = 1; out[k].forEach(function (n) { stack.push(n); }); }
      return false;
    }
    edges.forEach(function (e) {
      if (e.a === e.b || reaches(e.b, e.a)) { up[e.a + '>' + e.b] = true; return; }
      out[e.a].push(e.b); indeg[e.b]++;
    });
    var queue = keys.filter(function (k) { return !indeg[k]; }), left = {}; keys.forEach(function (k) { left[k] = indeg[k]; });
    while (queue.length) {
      var k = queue.shift();
      out[k].slice().sort().forEach(function (n) { if (layer[k] + 1 > layer[n]) layer[n] = layer[k] + 1; if (--left[n] === 0) queue.push(n); });
    }
    return { layer: layer, up: up };
  }

  /* Rows top to bottom by layering. Within a row the order reduces crossings (barycentre sweeps, ties by name). A row too
     wide for the screen is split into stacked rows; split rows never have a dependency between them. */
  function layoutItems(items, chips, links, portrait) {
    var n = items.length, GAPX = portrait ? 18 : 44, GAPY = 74, MAXW = portrait ? 340 : 1100;
    items.forEach(sizeItem);
    var L = layering(items, links), rows = [], i, k;
    items.forEach(function (t) { t.layer = L.layer[t.key]; });
    links.forEach(function (l) { l.up = !!L.up[l.a.key + '>' + l.b.key]; });
    var depth = 0; items.forEach(function (t) { if (t.layer > depth) depth = t.layer; });
    for (i = 0; i <= depth; i++) rows.push([]);
    items.slice().sort(function (a, b) { return a.key < b.key ? -1 : 1; }).forEach(function (t) { rows[t.layer].push(t); });
    var pred = {}, succ = {}; items.forEach(function (t) { pred[t.key] = []; succ[t.key] = []; });
    links.forEach(function (l) { if (!l.up) { succ[l.a.key].push(l.b.key); pred[l.b.key].push(l.a.key); } else { succ[l.b.key].push(l.a.key); pred[l.a.key].push(l.b.key); } });
    function posOf() { var p = {}; rows.forEach(function (r) { r.forEach(function (t, j) { p[t.key] = r.length > 1 ? j / (r.length - 1) : 0.5; }); }); return p; }
    function sweep(r, nbrs) {
      var p = posOf(), bc = {};
      r.forEach(function (t) { var ns = nbrs[t.key]; bc[t.key] = ns.length ? ns.reduce(function (s, x) { return s + p[x]; }, 0) / ns.length : p[t.key]; });
      r.sort(function (a, b) { return bc[a.key] - bc[b.key] || (a.key < b.key ? -1 : 1); });
    }
    for (k = 0; k < 4; k++) {
      for (i = 1; i < rows.length; i++) sweep(rows[i], pred);
      for (i = rows.length - 2; i >= 0; i--) sweep(rows[i], succ);
    }
    var lines = [];
    rows.forEach(function (r) {
      if (!r.length) return;
      var total = r.reduce(function (s, t) { return s + t.w + GAPX; }, -GAPX), parts = Math.max(1, Math.ceil(total / MAXW)), size = Math.ceil(r.length / parts);
      for (var s = 0; s < r.length; s += size) lines.push(r.slice(s, s + size));
    });
    var y = 0;
    lines.forEach(function (line) {
      var h = line.reduce(function (mx, t) { return Math.max(mx, t.h); }, 0), w = line.reduce(function (s, t) { return s + t.w + GAPX; }, -GAPX), x = -w / 2;
      line.forEach(function (t) { t.lx = x + t.w / 2; t.ly = y + h / 2; t.line = lines.indexOf(line); x += t.w + GAPX; });
      y += h + GAPY;
    });
    var b0 = { minX: Infinity, minY: Infinity, maxX: -Infinity, maxY: -Infinity };
    function grow(x1, y1, x2, y2) { if (x1 < b0.minX) b0.minX = x1; if (y1 < b0.minY) b0.minY = y1; if (x2 > b0.maxX) b0.maxX = x2; if (y2 > b0.maxY) b0.maxY = y2; }
    items.forEach(function (t) { grow(t.lx - t.w / 2, t.ly - t.h / 2, t.lx + t.w / 2, t.ly + t.h / 2); });
    if (!n) b0 = { minX: -140, maxX: 140, minY: -30, maxY: 30 };
    var chipY = b0.maxY + 56, rowW = portrait ? 330 : Math.max(b0.maxX - b0.minX, 420), crow = [[]], cx0 = (b0.minX + b0.maxX) / 2;
    chips.forEach(function (ch) {
      ch.w = Math.ceil(ch.label.length * 7 + 30); ch.h = 30;
      var cur = crow[crow.length - 1], cw = cur.reduce(function (s, q) { return s + q.w + 12; }, 0);
      if (cur.length && cw + ch.w > rowW) { crow.push([]); cur = crow[crow.length - 1]; }
      cur.push(ch);
    });
    crow.forEach(function (row, ri) {
      var w = row.reduce(function (s, q) { return s + q.w + 12; }, -12), x = cx0 - w / 2;
      row.forEach(function (ch) { ch.lx = x + ch.w / 2; ch.ly = chipY + ri * 42; x += ch.w + 12; grow(ch.lx - ch.w / 2, ch.ly - 15, ch.lx + ch.w / 2, ch.ly + 15); });
    });
    var mx = (b0.minX + b0.maxX) / 2, my = (b0.minY + b0.maxY) / 2;
    items.forEach(function (t) { t.lx -= mx; t.ly -= my; });
    chips.forEach(function (c) { c.lx -= mx; c.ly -= my; });
    items.layout = { bounds: { minX: b0.minX - mx, maxX: b0.maxX - mx, minY: b0.minY - my, maxY: b0.maxY - my }, rows: lines.length, portrait: portrait };
  }

  // the arrows of a package screen: one per pair of children, with the words for its label
  function arrowLabel(l) {
    var parts = [];
    if (l.added) parts.push(l.added + ' new');
    if (l.removed) parts.push(l.removed + ' removed');
    return parts.length ? parts.join(', ') : String(l.count);
  }
  function itemName(it) { return it.kind === 'town' ? it.label : it.cls.name; }
  // the class-to-class dependencies behind an arrow, each as a sentence: [{ text, status }], added and removed first
  function arrowSentences(link) {
    var out = (link.raw || []).map(function (l) {
      var a = l.a.name, b = l.b.name, calls = callList(l.calls), body;
      if (l.nature === 'is') body = (l.relations.indexOf('extends') >= 0 ? 'extends ' : 'implements ') + b;
      else if (l.nature === 'calls') body = 'calls ' + b + (calls.length ? ' (' + calls.join(', ') + ')' : '');
      else if (l.nature === 'made-of') body = 'is made of ' + b;
      else if (l.nature === 'reads') body = 'reads ' + b;
      else body = preciseWords(l.relations, 'out') + ' ' + b;
      return { text: a + ' ' + body, status: l.status, order: l.status === 'unchanged' ? 1 : 0 };
    });
    out.sort(function (x, y) { return x.order - y.order || (x.text < y.text ? -1 : 1); });
    return out.map(function (x) { return { text: x.text, status: x.status }; });
  }

  /* ---------- big picture: the classes of a whole package, bands by sub-package, only the wiring as arrows ---------- */

  var DATA_PACKAGES = ['dto', 'model', 'payload', 'entity'];   // a class in a package named like this is data
  var BIG_BUDGET = 40;                                          // named classes on a wide screen; changed ones are never dropped
  // a data class carries data rather than behaviour: DTO, entity, record, enum, or it lives in a data package
  function isDataClass(c) { return isData(c) || DATA_PACKAGES.indexOf(c.pkg.name) >= 0; }

  /* The classes below package q, grouped in bands (one per direct sub-package, plus one for classes directly in q), the bands
     stacked in dependency order (a band above the ones it depends on). Each band keeps its behaviour classes, in groups per
     deeper package, ordered to shorten the arrows; its data classes are a chip, or small pills when opts.showData. Arrows are the
     calls and is-a dependencies between drawn classes. opts: { portrait, showData }. */
  function bigPicture(idx, q, opts) {
    opts = opts || {};
    var portrait = !!opts.portrait, showData = !!opts.showData, key = 'big:' + q.id + (portrait ? 'p' : 'l') + (showData ? 'd' : '');
    if (idx.cache[key]) return idx.cache[key];
    var selfKey = q.id + '#self', bandOf = {}, bands = {}, order = [];
    function bandFor(c) {
      var ch = childOf(c, q), k = ch === c ? selfKey : ch.id;
      if (!bands[k]) {
        bands[k] = { key: k, pkg: ch === c ? null : ch, label: ch === c ? 'in ' + (relName(idx, q) || q.name) : townLabel(ch), classes: [], data: [] };
        order.push(bands[k]);
      }
      return bands[k];
    }
    var all = idx.classes.filter(function (c) { return inside(c, q); });
    all.forEach(function (c) { var b = bandFor(c); bandOf[c.id] = b; (isDataClass(c) ? b.data : b.classes).push(c); });
    // order of the bands: the same layering as the drill-down, from the dependencies between the bands
    var pairs = {}, bl = [];
    idx.classLinks.forEach(function (l) {
      var ba = bandOf[l.a.id], bb = bandOf[l.b.id];
      if (!ba || !bb || ba === bb) return;
      var k = ba.key + '>' + bb.key;
      if (!pairs[k]) { pairs[k] = { a: { key: ba.key }, b: { key: bb.key }, count: 0 }; bl.push(pairs[k]); }
      pairs[k].count++;
    });
    var lay = layering(order.map(function (b) { return { key: b.key }; }), bl);
    order.forEach(function (b) { b.layer = lay.layer[b.key]; });
    order.sort(function (a, b) { return a.layer - b.layer || (a.key < b.key ? -1 : 1); });
    // wiring: calls and is-a between behaviour classes
    var wires = idx.classLinks.filter(function (l) { return (l.nature === 'calls' || l.nature === 'is') && l.a !== l.b && bandOf[l.a.id] && bandOf[l.b.id] && !isDataClass(l.a) && !isDataClass(l.b); });
    var degree = {}; wires.forEach(function (l) { degree[l.a.id] = (degree[l.a.id] || 0) + 1; degree[l.b.id] = (degree[l.b.id] || 0) + 1; });
    // budget: changed classes first, then the most connected
    var behaviour = []; order.forEach(function (b) { behaviour = behaviour.concat(b.classes); });
    var ranked = behaviour.slice().sort(function (a, b) {
      return ((b.status !== 'unchanged') - (a.status !== 'unchanged')) || ((degree[b.id] || 0) - (degree[a.id] || 0)) || (a.id < b.id ? -1 : 1);
    });
    var keep = {}; ranked.forEach(function (c, i) { if (i < BIG_BUDGET || c.status !== 'unchanged') keep[c.id] = true; });
    var shownMap = {};
    order.forEach(function (b) {
      b.shown = b.classes.filter(function (c) { return keep[c.id]; }); b.more = b.classes.filter(function (c) { return !keep[c.id]; });
      b.shown.forEach(function (c) { shownMap[c.id] = true; });
      b.pills = b.shown.map(function (c) { return { cls: c, data: false, band: b, group: c.pkg.id }; });
      if (showData) b.data.slice().sort(byName).forEach(function (c) { b.pills.push({ cls: c, data: true, band: b, group: c.pkg.id }); });
    });
    var byId = {}; order.forEach(function (b) { b.pills.forEach(function (p) { byId[p.cls.id] = p; }); });
    var seen = {}, arrows = [];
    wires.forEach(function (l) {
      var a = byId[l.a.id], b = byId[l.b.id], k = l.a.id + '>' + l.b.id;
      if (!a || !b || a.data || b.data) return;
      if (seen[k]) { if (l.status !== 'unchanged' && seen[k].status === 'unchanged') seen[k].status = l.status; return; }
      seen[k] = { a: a, b: b, status: l.status, nature: l.nature }; arrows.push(seen[k]);
    });
    // ordering inside each band: groups stay together, members and groups sorted by where their neighbours are
    var nbrs = {}; arrows.forEach(function (e) { (nbrs[e.a.cls.id] = nbrs[e.a.cls.id] || []).push(e.b.cls.id); (nbrs[e.b.cls.id] = nbrs[e.b.cls.id] || []).push(e.a.cls.id); });
    order.forEach(function (b) { b.pills.sort(function (x, y) { return (x.group < y.group ? -1 : x.group > y.group ? 1 : 0) || (x.data - y.data) || byName(x.cls, y.cls); }); });
    function rank() { var r = {}; order.forEach(function (b) { b.pills.forEach(function (p, i) { r[p.cls.id] = b.pills.length > 1 ? i / (b.pills.length - 1) : 0.5; }); }); return r; }
    for (var sweep = 0; sweep < 6; sweep++) {
      order.forEach(function (b) {
        var r = rank(), bc = {};
        b.pills.forEach(function (p) { var ns = nbrs[p.cls.id]; bc[p.cls.id] = ns && ns.length ? ns.reduce(function (s, id) { return s + r[id]; }, 0) / ns.length : r[p.cls.id]; });
        var groups = {}, gorder = [];
        b.pills.forEach(function (p) { if (!groups[p.group]) { groups[p.group] = []; gorder.push(p.group); } groups[p.group].push(p); });
        gorder.forEach(function (g) { groups[g].sort(function (x, y) { return (x.data - y.data) || (bc[x.cls.id] - bc[y.cls.id]) || byName(x.cls, y.cls); }); });
        gorder.sort(function (g1, g2) {
          var m1 = groups[g1].reduce(function (s, p) { return s + bc[p.cls.id]; }, 0) / groups[g1].length, m2 = groups[g2].reduce(function (s, p) { return s + bc[p.cls.id]; }, 0) / groups[g2].length;
          return m1 - m2 || (g1 < g2 ? -1 : 1);
        });
        b.pills = []; gorder.forEach(function (g) { b.pills = b.pills.concat(groups[g]); });
      });
    }
    // chips
    order.forEach(function (b) {
      b.chips = [];
      if (b.data.length && !showData) {
        var ch = b.data.filter(function (c) { return c.status !== 'unchanged'; }).length;
        b.chips.push({ kind: 'classes', label: count(b.data.length, NOUN.data, NOUN.datas) + (ch ? ', ' + ch + ' changed' : ''), classes: b.data });
      }
      if (b.more.length) b.chips.push({ kind: 'classes', label: '+' + b.more.length + ' more', classes: b.more });
    });
    // layout: bands top to bottom, rows of named classes inside a band
    var HG = 10, RG = 8, H = 22, HD = 18, BAND_GAP = 46, PAD = 10, LABEL_H = 22;
    var maxW = portrait ? 340 : 1180, natural = 0;
    order.forEach(function (b) { b.pills.forEach(function (p) { p.w = p.data ? Math.ceil(p.cls.name.length * 6.2 + 18) : Math.ceil(p.cls.name.length * 7.25 + 30); p.h = p.data ? HD : H; }); });
    order.forEach(function (b) { natural = Math.max(natural, b.pills.reduce(function (s, p) { return s + p.w + HG; }, PAD * 2 - HG)); });
    var W = Math.min(maxW, Math.max(natural, portrait ? 300 : 560)), y = 0;
    order.forEach(function (b) {
      b.x = -W / 2; b.w = W; b.y = y; var cy = y + PAD + LABEL_H, groups = {}, gorder = [];
      b.pills.forEach(function (p) { if (!groups[p.group]) { groups[p.group] = []; gorder.push(p.group); } groups[p.group].push(p); });
      b.captions = [];
      gorder.forEach(function (g, gi) {
        if (gorder.length > 1) { b.captions.push({ text: g === (b.pkg ? b.pkg.id : q.id) ? '(directly here)' : g.slice((b.pkg ? b.pkg.id : q.id).length + 1), x: b.x + PAD, y: cy + 10 }); cy += 18; }
        var x = b.x + PAD, rowH = 0;
        groups[g].forEach(function (p) {
          if (x + p.w > b.x + W - PAD && x > b.x + PAD) { x = b.x + PAD; cy += rowH + RG; rowH = 0; }
          p.x = x + p.w / 2; p.y = cy + p.h / 2; x += p.w + HG; rowH = Math.max(rowH, p.h);
        });
        cy += rowH + (gi < gorder.length - 1 ? RG + 8 : 0);
      });
      cy += RG;
      b.chipItems = [];
      var cx = b.x + PAD;
      b.chips.forEach(function (c) {
        c.w = Math.ceil(c.label.length * 7 + 30); c.h = 26;
        if (cx + c.w > b.x + W - PAD && cx > b.x + PAD) { cx = b.x + PAD; cy += 32; }
        c.x = cx + c.w / 2; c.y = cy + c.h / 2 + 2; cx += c.w + 10;
      });
      if (b.chips.length) cy += 34;
      b.h = cy + PAD - y; y += b.h + BAND_GAP;
    });
    var total = Math.max(0, y - BAND_GAP), top = -total / 2;
    order.forEach(function (b) {
      b.y += top;
      b.pills.forEach(function (p) { p.y += top; }); b.captions.forEach(function (c) { c.y += top; }); b.chips.forEach(function (c) { c.y += top; });
    });
    var bounds = { minX: -W / 2, maxX: W / 2, minY: top, maxY: top + total };
    var nData = 0, nBeh = behaviour.length, changed = 0, added = 0;
    all.forEach(function (c) { if (isDataClass(c)) nData++; if (c.status === 'added') added++; else if (c.status !== 'unchanged') changed++; });
    var out = { pkg: q, bands: order, arrows: arrows, bounds: bounds, layout: { bounds: bounds }, stubs: destinations(idx, q).slice(0, MAX_STUBS), moreStubs: Math.max(0, destinations(idx, q).length - MAX_STUBS),
      counts: { behaviour: nBeh, data: nData, shown: Object.keys(shownMap).length, changed: changed, added: added }, showData: showData, portrait: portrait };
    out.sentence = bigSentence(idx, q, out);
    return (idx.cache[key] = out);
  }

  // the class and the classes at the other end of the arrows that touch it
  function bigNeighbours(big, cls) {
    var ids = {}; ids[cls.id] = true;
    big.arrows.forEach(function (e) { if (e.a.cls === cls) ids[e.b.cls.id] = true; else if (e.b.cls === cls) ids[e.a.cls.id] = true; });
    return ids;
  }

  function bigSentence(idx, q, big) {
    var c = big.counts, name = relName(idx, q) || q.name, nb = big.bands.filter(function (b) { return b.pkg; }).length;
    var t = name + ': ' + count(c.behaviour, NOUN.cls, NOUN.clss) + ' that do the work' + (nb ? ', in ' + count(nb, NOUN.pkg) : '') + (c.data ? (nb ? ', and ' : ' and ') + count(c.data, NOUN.data, NOUN.datas) : '') + '.';
    var parts = [];
    if (c.changed) parts.push(c.changed + ' changed');
    if (c.added) parts.push(c.added + ' new');
    return parts.length ? t + ' ' + parts.join(', ') + '.' : t;
  }

  /* ---------- class details: methods, neighbours, changes ---------- */

  function sortMethods(methods) {
    return methods.map(function (m, i) { return { m: m, i: i }; }).sort(function (a, b) {
      return (VIS_ORDER[a.m.visibility] - VIS_ORDER[b.m.visibility]) || ((b.m.constructor ? 1 : 0) - (a.m.constructor ? 1 : 0)) || (a.m.line - b.m.line) || (a.i - b.i);
    }).map(function (x) { return x.m; });
  }

  // links of a class grouped by relation; dir 'out' or 'in'. [{ relation, phrase, items: [{ cls, status }] }]
  function groupLinks(idx, cls, dir) {
    var lo = idx.linksOf[cls.id], groups = {}, order = [];
    if (!lo) return [];
    (dir === 'in' ? lo['in'] : lo.out).forEach(function (l) {
      var other = dir === 'in' ? l.a : l.b;
      (l.relations.length ? l.relations : ['depends']).forEach(function (r) {
        if (!groups[r]) { groups[r] = { relation: r, phrase: PHRASES[r][dir === 'in' ? 1 : 0], items: [] }; order.push(r); }
        groups[r].items.push({ cls: other, status: l.status });
      });
    });
    order.sort(function (a, b) { var ia = RELATIONS.indexOf(a), ib = RELATIONS.indexOf(b); return (ia < 0 ? 99 : ia) - (ib < 0 ? 99 : ib); });
    return order.map(function (r) { groups[r].items.sort(function (p, q) { return byName(p.cls, q.cls); }); return groups[r]; });
  }

  /* What a class changed in this branch, in plain words: { empty, lines, lineKinds, methods, fields, links, lineCounts }.
     lineKinds says, for each line, whether it is an "added", "removed" or "changed" kind of fact. */
  function changeFacts(idx, c) {
    var facts = { empty: true, lines: [], lineKinds: [], methods: { added: [], changed: [], removed: [] }, fields: { added: [], changed: [], removed: [] }, links: [], lineCounts: null };
    function push(text, kind) { facts.lines.push(text); facts.lineKinds.push(kind); }
    if (c.status === 'unchanged') return facts;
    if (c.status === 'added') push('New class, ' + c.lines + ' lines.', 'added');
    else if (c.status === 'removed') push('Class removed, ' + c.lines + ' lines.', 'removed');
    else {
      ['added', 'changed', 'removed'].forEach(function (k) {
        var fn = [];
        c.fields.forEach(function (f) { if (f.status === k && fn.indexOf(f.name) < 0) fn.push(f.name); });
        facts.fields[k] = fn;
        if (fn.length) push(fn.length === 1 ? 'Field ' + fn[0] + ' ' + k + '.' : 'Fields ' + k + ': ' + fn.join(', ') + '.', k);
      });
      ['added', 'changed', 'removed'].forEach(function (k) {
        var names = [];
        c.methods.forEach(function (m) { if (m.status === k && names.indexOf(m.name) < 0) names.push(m.name); });
        facts.methods[k] = names;
        if (names.length) push('Methods ' + k + ': ' + names.join(', ') + '.', k);
      });
      facts.lineCounts = { added: c.linesAdded, removed: c.linesRemoved };
      if (c.linesAdded || c.linesRemoved) push(c.linesAdded + ' lines added, ' + c.linesRemoved + ' removed.', '');
    }
    var lo = c.status !== 'changed' ? { out: [], 'in': [] } : idx.linksOf[c.id], groups = {}, order = [];
    function add(l, dir) {
      if (l.status === 'unchanged') return;
      var other = dir === 'in' ? l.a : l.b, verb = natureVerb(l.nature, dir, l.relations), key;
      if (l.nature === 'other' && l.status === 'added') verb = 'also ' + verb;
      key = l.status + '|' + dir + '|' + verb;
      if (!groups[key]) { groups[key] = { status: l.status, dir: dir, nature: l.nature, verb: verb, names: [], items: [] }; order.push(key); }
      var calls = l.nature === 'calls' ? callList(l.calls) : [];
      groups[key].names.push(other.name + (calls.length ? ' (' + calls.join(', ') + ')' : '')); groups[key].items.push(other.name);
    }
    lo.out.forEach(function (l) { add(l, 'out'); }); lo['in'].forEach(function (l) { add(l, 'in'); });
    order.sort(function (x, y) {
      var gx = groups[x], gy = groups[y];
      return (gx.status === gy.status ? 0 : gx.status === 'added' ? -1 : 1) || (gx.dir === gy.dir ? 0 : gx.dir === 'out' ? -1 : 1) || NATURE_ROW[gx.nature][6] - NATURE_ROW[gy.nature][6];
    });
    order.forEach(function (key) {
      var g = groups[key]; g.names.sort();
      var text = (g.status === 'added' ? 'Now ' : 'No longer ') + g.verb + ' ' + g.names.join(', ') + '.';
      facts.links.push({ status: g.status, dir: g.dir, nature: g.nature, verb: g.verb, names: g.items.slice().sort(), described: g.names, text: text }); push(text, g.status);
    });
    facts.empty = facts.lines.length === 0;
    return facts;
  }

  /* ---------- the anatomy of a class: members in named groups ---------- */

  var MEMBER_BUDGET = 12;     // named members on the canvas in total
  // [id, title, short name for a chip, drawing priority (lower is kept first), column]
  var GROUPS = [
    ['dependency', 'Depends on', 'dependencies', 3, 'fields'], ['state', 'State', 'state', 5, 'fields'], ['constant', 'Constants', 'constants', 99, 'fields'],
    ['constructor', 'Constructors', 'constructors', 4, 'methods'], ['endpoint', 'Entry points', 'entry points', 1, 'methods'], ['operation', 'Operations', 'operations', 2, 'methods'],
    ['internal', 'Internal', 'internal', 6, 'methods'], ['accessor', 'Accessors', 'accessors', 99, 'methods']
  ];
  function groupOf(m) {
    if (m.member === 'field') return m.kind === 'dependency' ? 'dependency' : m.kind === 'constant' ? 'constant' : 'state';  // record components are state
    if (m.kind === 'constructor') return 'constructor';
    if (m.kind === 'endpoint') return 'endpoint';
    if (m.kind === 'accessor') return 'accessor';
    if (m.kind === 'helper' || m.visibility === 'private') return 'internal';
    return 'operation';
  }
  // changed members first, then public before protected, package and private, then source order
  function memberOrder(a, b) {
    return ((b.status !== 'unchanged') - (a.status !== 'unchanged')) || (VIS_ORDER[a.visibility] - VIS_ORDER[b.visibility]) || ((a.line || 0) - (b.line || 0)) || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0);
  }
  // all members of a class by group, in a fixed group order; empty groups are left out
  function anatomy(c) {
    var by = Object.create(null);
    c.fields.concat(c.methods).forEach(function (m) { (by[groupOf(m)] = by[groupOf(m)] || []).push(m); });
    return GROUPS.filter(function (g) { return by[g[0]]; }).map(function (g) {
      return { id: g[0], title: g[1], short: g[2], pri: g[3], column: g[4], members: by[g[0]].slice().sort(memberOrder) };
    });
  }
  function typeNames(t) { return String(t || '').match(/[A-Za-z_][A-Za-z0-9_]*/g) || []; }

  /* ---------- the nature of a dependency, and the classes a class uses or is used by ---------- */

  // [nature, caption (this class -> other), caption (other -> this class), word on a link, short word for a chip out, in, priority]
  var NATURES = [
    ['is', 'Is a', 'Extended by', 'is a', 'is a', 'extended by', 3], ['calls', 'Calls', 'Called by', 'calls', 'calls', 'called by', 1],
    ['made-of', 'Made of', 'Held by', 'made of', 'made of', 'held by', 2], ['reads', 'Reads', 'Read by', 'reads', 'reads', 'read by', 2.5]
  ];
  var NATURE_ROW = {}; NATURES.forEach(function (n) { NATURE_ROW[n[0]] = n; });
  // 'other' (takes, returns, creates, throws, annotated, mentions) is not drawn at the class level; it keeps a priority for ordering only
  NATURE_ROW.other = ['other', '', '', '', '', '', 4];
  // A data class is a DTO, an Entity, a record or an enum; anything else is a behaviour class.
  function isData(c) { return !!c && (c.role === 'DTO' || c.role === 'Entity' || c.type === 'record' || c.type === 'enum'); }
  // first match wins: is (extends, implements), calls (calls a behaviour class), made-of (holds), reads (calls a data class), other (anything else)
  function nature(rels, target) {
    rels = rels || [];
    if (rels.indexOf('extends') >= 0 || rels.indexOf('implements') >= 0) return 'is';
    // A front end sending a request to an endpoint relies on it as on a call.
    var calls = rels.indexOf('calls') >= 0 || rels.indexOf('requests') >= 0;
    if (calls && !isData(target)) return 'calls';
    if (rels.indexOf('holds') >= 0) return 'made-of';
    return calls ? 'reads' : 'other';
  }
  function natureWord(nat) { return NATURE_ROW[nat][3]; }
  // wording of a link seen from a class, e.g. "calls" going out and "is called by" coming in
  function natureVerb(nat, dir, rels) {
    if (nat === 'is' && dir === 'out') return rels.indexOf('extends') >= 0 ? 'extends' : 'implements';
    if (nat === 'is') return rels.indexOf('extends') >= 0 ? 'extended by' : 'implemented by';
    if (nat === 'other') return preciseWords(rels, dir);
    return dir === 'in' ? ({ calls: 'called by', 'made-of': 'held by', reads: 'read by' })[nat] : ({ calls: 'calls', 'made-of': 'holds', reads: 'reads' })[nat];
  }
  // the precise word(s) of a relation that is not drawn as a group: takes, returns, creates, throws, annotated with, mentions
  function preciseWords(rels, dir) {
    var w = rels.filter(function (r) { return PHRASES[r]; }).map(function (r) { return PHRASES[r][dir === 'in' ? 1 : 0]; });
    return w.length ? w.join(', ') : (dir === 'in' ? 'used by' : 'uses');
  }
  function callList(calls) { return (calls || []).map(function (c) { return c.method; }); }

  /* Overloads: when several methods share a name, a label that tells them apart. The parameter count if that is enough,
     else the first parameter type and how many follow, else all parameter types. */
  function paramTypes(sig) {
    var open = sig.indexOf('('), close = sig.lastIndexOf(')');
    if (open < 0 || close < open) return [];
    var inner = sig.slice(open + 1, close), parts = [], depth = 0, cur = '';
    for (var i = 0; i < inner.length; i++) {
      var ch = inner[i];
      if (ch === '<') depth++; else if (ch === '>') depth--;
      if (ch === ',' && depth === 0) { parts.push(cur); cur = ''; } else cur += ch;
    }
    if (cur.trim()) parts.push(cur);
    return parts.map(function (p) { p = p.trim().replace(/@\w+(\([^)]*\))?\s*/g, '').replace(/\bfinal\s+/, ''); var k = p.lastIndexOf(' '); return k > 0 ? p.slice(0, k).trim() : p; });
  }
  function overloadLabels(methods) {
    var by = Object.create(null), out = new Map();
    methods.forEach(function (m) { (by[m.name] = by[m.name] || []).push(m); });
    Object.keys(by).forEach(function (name) {
      var set = by[name];
      if (set.length === 1) { out.set(set[0], set[0].constructor ? 'new ' + name + '()' : name + '()'); return; }
      var levels = [
        function (t) { return name + '(' + (t.length === 0 ? '' : t.length + (t.length === 1 ? ' param' : ' params')) + ')'; },
        function (t) { return name + '(' + (t.length ? t[0] + (t.length > 1 ? ', +' + (t.length - 1) : '') : '') + ')'; },
        function (t) { return name + '(' + t.join(', ') + ')'; }
      ];
      var chosen = levels[2];
      for (var i = 0; i < levels.length; i++) {
        var seen = {}, ok = true;
        set.forEach(function (m) { var l = levels[i](paramTypes(m.signature)); if (seen[l]) ok = false; seen[l] = true; });
        if (ok) { chosen = levels[i]; break; }
      }
      set.forEach(function (m) { out.set(m, (m.constructor ? 'new ' : '') + chosen(paramTypes(m.signature))); });
    });
    return out;
  }

  // the other class of every link of c, one entry per direction: nature, relations, called methods, the fields that hold it
  function relatedClasses(idx, c) {
    var lo = idx.linksOf[c.id], out = [];
    function add(l, dir) {
      var other = dir === 'out' ? l.b : l.a;
      if (other === c) return;
      var nat = l.nature, via = [];
      if (dir === 'out' && l.relations.indexOf('holds') >= 0) {
        c.fields.forEach(function (f) { if (typeNames(f.type).indexOf(other.name) >= 0) via.push(f); });
      }
      var held = via.some(function (f) { return f.kind === 'dependency'; });
      out.push({ cls: other, dir: dir, nature: nat, relations: l.relations, calls: l.calls, status: l.status, via: via,
        neverCalled: dir === 'out' && nat === 'made-of' && held });
    }
    lo.out.forEach(function (l) { add(l, 'out'); }); lo['in'].forEach(function (l) { add(l, 'in'); });
    return out;
  }
  // dependencies that are not a group: [{ cls, status, word, dir }] with the precise word (takes, returns, creates, mentions ...)
  function alsoList(idx, c, dir) {
    return relatedClasses(idx, c).filter(function (e) { return e.dir === dir && e.nature === 'other'; })
      .map(function (e) { return { cls: e.cls, status: e.status, word: preciseWords(e.relations, dir), relations: e.relations, dir: dir }; })
      .sort(function (a, b) { return byName(a.cls, b.cls); });
  }
  // links grouped by nature for the details panel: [{ nature, dir, title, items }], going out first, in the order of NATURES
  function natureGroups(idx, c, dir) {
    var by = {};
    relatedClasses(idx, c).filter(function (e) { return e.dir === dir && e.nature !== 'other'; }).forEach(function (e) { (by[e.nature] = by[e.nature] || []).push(e); });
    return NATURES.filter(function (n) { return by[n[0]]; }).map(function (n) {
      return { nature: n[0], dir: dir, title: dir === 'out' ? n[1] : n[2], items: by[n[0]].sort(function (a, b) { return byName(a.cls, b.cls); }) };
    });
  }

  var LINK_BUDGET = 10;      // related classes drawn at the class level

  /* Class level: the class, its members in groups (at most MEMBER_BUDGET named; changed members first, then entry
     points, operations and dependencies; a chip per group for the rest) and the classes it uses or is used by to, grouped by
     nature (is a, calls, made of, reads, then the same coming in), at most LINK_BUDGET drawn: changed links first, then
     calls, made-of, the rest. Layout: three columns (fields, methods, related classes) on wide canvases, one on phones. */
  function essClass(idx, c, opts) {
    var portrait = !!(opts && opts.portrait);
    var groups = anatomy(c), cand = [];
    groups.forEach(function (g, gi) {
      g.total = g.members.length; var depSeen = 0;
      g.members.forEach(function (m, i) { cand.push({ m: m, g: g, gi: gi, i: i, pri: (g.id === 'dependency' && ++depSeen <= 3) || m.status !== 'unchanged' ? 0 : g.pri }); });
    });
    cand.sort(function (a, b) { return a.pri - b.pri || a.gi - b.gi || a.i - b.i; });
    var keep = new Set();
    cand.filter(function (x) { return x.pri < 99 || x.m.status !== 'unchanged'; }).slice(0, portrait ? 8 : MEMBER_BUDGET).forEach(function (x) { keep.add(x.m); });
    var shownCount = 0;
    groups.forEach(function (g) {
      g.shown = g.members.filter(function (m) { return keep.has(m); });
      g.hidden = g.members.filter(function (m) { return !keep.has(m); });
      g.chip = g.hidden.length ? { kind: 'members', label: '+' + g.hidden.length + ' ' + g.short, title: g.title + ' (' + g.total + ')', members: g.members } : null;
      shownCount += g.shown.length;
    });
    // related classes
    var entries = relatedClasses(idx, c).filter(function (e) { return e.nature !== 'other'; });
    entries.forEach(function (e) { e.pri = (e.status !== 'unchanged' ? 0 : NATURE_ROW[e.nature][6]) + (e.dir === 'in' ? 0.5 : 0); });
    var ranked = entries.slice().sort(function (a, b) { return a.pri - b.pri || b.cls.fanIn - a.cls.fanIn || byName(a.cls, b.cls); });
    var keepL = new Set(ranked.slice(0, portrait ? 7 : LINK_BUDGET));
    var lgroups = [];
    ['out', 'in'].forEach(function (dir) {
      NATURES.forEach(function (n) {
        var all = entries.filter(function (e) { return e.dir === dir && e.nature === n[0]; });
        if (!all.length) return;
        all.sort(function (a, b) { return a.pri - b.pri || byName(a.cls, b.cls); });
        var shown = all.filter(function (e) { return keepL.has(e); }), hidden = all.filter(function (e) { return !keepL.has(e); });
        lgroups.push({ id: dir + '|' + n[0], dir: dir, nature: n[0], title: dir === 'out' ? n[1] : n[2], total: all.length, shown: shown, hidden: hidden, entries: all,
          chip: hidden.length ? { kind: 'classes', label: '+' + hidden.length + ' ' + (dir === 'out' ? n[4] : n[5]), title: (dir === 'out' ? n[1] : n[2]) + ' (' + all.length + ')', entries: all } : null });
      });
    });
    // layout in px-like units; a member row is ROW tall, a related class two lines tall
    var ROW = 22, LROW = 42, CAP = 24, GAPY = 14, COLW = 250, TOP = 74, b = { minX: Infinity, minY: Infinity, maxX: -Infinity, maxY: -Infinity };
    function grow(x1, y1, x2, y2) { if (x1 < b.minX) b.minX = x1; if (y1 < b.minY) b.minY = y1; if (x2 > b.maxX) b.maxX = x2; if (y2 > b.maxY) b.maxY = y2; }
    var cols = { fields: [], methods: [] }, headers = [];
    groups.forEach(function (g) { cols[g.column].push(g); });
    var x0s = portrait ? { fields: -150, methods: -150, links: -150 } : { fields: -COLW * 1.5 - 14, methods: -COLW / 2, links: COLW / 2 + 14 };
    function chipAt(g, x0, y) { g.chip.lx = x0; g.chip.ly = y + 4; g.chip.w = Math.ceil(g.chip.label.length * 7 + 26); g.chip.h = 26; return y + 34; }
    function lay(colName, y, title, total) {
      var x0 = x0s[colName];
      headers.push({ text: title, count: total, lx: x0, ly: y }); grow(x0, y - 12, x0 + COLW - 20, y + 4);
      y += CAP;
      (cols[colName] || []).forEach(function (g) {
        g.lx = x0; g.ly = y; y += CAP - 2;
        g.shown.forEach(function (m) { m.lx = x0; m.ly = y; y += ROW; });
        if (g.chip) y = chipAt(g, x0, y);
        y += GAPY - 4;
      });
      grow(x0, y - 10, x0 + COLW - 20, y);
      return y;
    }
    var y = TOP;
    if (portrait) {
      if (cols.fields.length) y = lay('fields', y, 'FIELDS', c.fields.length) + 10;
      if (cols.methods.length) y = lay('methods', y, 'METHODS', c.methods.length) + 10;
    } else { lay('fields', TOP, 'FIELDS', c.fields.length); lay('methods', TOP, 'METHODS', c.methods.length); }
    var ly = portrait ? y : TOP, lx0 = x0s.links;
    if (lgroups.length) {
      var lastDir = null;
      lgroups.forEach(function (g) {
        if (lastDir && g.dir !== lastDir) ly += 16; // a little space separates what it uses from what uses it
        lastDir = g.dir;
        g.lx = lx0; g.ly = ly; ly += CAP - 2;
        g.shown.forEach(function (e) { e.lx = lx0; e.ly = ly + 8; e.r = e.status !== 'unchanged' || e.cls.status !== 'unchanged' ? 6 : 4.5; ly += LROW; });
        if (g.chip) ly = chipAt(g, lx0, ly);
        ly += GAPY - 4;
      });
      grow(lx0, ly - 10, lx0 + COLW - 20, ly);
    }
    var centre = { lx: 0, ly: 0, r: Math.min(26, 8 + 1.8 * Math.sqrt(changeScore(c) || c.lines / 4)) };
    grow(-120, -50, 120, 46);
    var mx = (b.minX + b.maxX) / 2, my = (b.minY + b.maxY) / 2;
    function shift(o) { o.lx -= mx; o.ly -= my; }
    [centre].concat(headers, groups, lgroups).forEach(shift);
    groups.forEach(function (g) { g.shown.forEach(shift); if (g.chip) shift(g.chip); });
    lgroups.forEach(function (g) { g.shown.forEach(shift); if (g.chip) shift(g.chip); });
    var labels = overloadLabels(groups.reduce(function (all, g) { return all.concat(g.shown.filter(function (m) { return m.member === 'method'; })); }, []));
    return { cls: c, groups: groups, linkGroups: lgroups, headers: headers, centre: centre, shownCount: shownCount, labels: labels, relatedTotal: entries.length,
      relatedShown: lgroups.reduce(function (n, g) { return n + g.shown.length; }, 0),
      bounds: { minX: b.minX - mx, maxX: b.maxX - mx, minY: b.minY - my, maxY: b.maxY - my }, portrait: portrait, sentence: classSentence(idx, c) };
  }

  /* ---------- sentences ---------- */

  function statusNames(list, status) { return list.filter(function (x) { return x.status === status; }).map(function (x) { return x.label || x.name; }); }

  // One sentence group per package: sizes, then what this branch does below it.
  function packageSentence(idx, q) {
    var name = relName(idx, q), parts = [];
    var nPk = q.children.length, nCl = q.classes.length;
    if (nPk && nCl) parts.push(count(nCl, NOUN.cls, NOUN.clss) + ' and ' + count(nPk, NOUN.pkg));
    else if (nPk) parts.push(count(nPk, NOUN.pkg));
    else parts.push(count(nCl, NOUN.cls, NOUN.clss));
    var text = name + ': ' + parts[0] + '.';
    if (!hasChanges(idx)) {
      var kids = q.children.map(function (p) { return { name: townLabel(p), n: p.n }; }).concat(q.classes.map(function (c) { return { name: c.name, n: c.lines / 1000 }; }));
      kids.sort(function (a, b) { return b.n - a.n; });
      return text + ' ' + count(q.n, NOUN.cls, NOUN.clss) + ' in all' + (kids.length > 1 ? ', the largest is ' + kids[0].name : '') + '.';
    }
    var c = q.counts;
    if (!changedCount(c)) {
      var other = idx.classLinks.filter(function (l) { return l.status !== 'unchanged' && (inside(l.a, q) || inside(l.b, q)); }).length;
      return text + ' No ' + NOUN.cls + ' here changed in this branch' + (other ? ', but ' + count(other, 'dependency', 'dependencies') + ' to or from it did' : '') + '.';
    }
    var towns = q.children.map(function (p) { return { label: townLabel(p), status: p.counts.added === p.n ? 'added' : p.counts.removed === p.n ? 'removed' : changedCount(p.counts) ? 'changed' : 'unchanged' }; });
    var cl = [];
    var added = statusNames(towns, 'added'), removed = statusNames(towns, 'removed'), chg = statusNames(towns, 'changed');
    if (added.length) cl.push('adds ' + listNames(added));
    if (chg.length) cl.push('changes ' + listNames(chg));
    if (removed.length) cl.push('removes ' + listNames(removed));
    if (cl.length) text += ' This branch ' + (cl.length === 1 ? cl[0] : cl.slice(0, -1).join(', ') + ' and ' + cl[cl.length - 1]) + '.';
    var direct = q.classes.filter(function (k) { return k.status !== 'unchanged'; });
    var newC = direct.filter(function (k) { return k.status === 'added'; }), goneC = direct.filter(function (k) { return k.status === 'removed'; }), chgC = direct.filter(function (k) { return k.status === 'changed'; });
    if (newC.length) text += ' ' + listNames(newC.map(function (k) { return k.name; })) + (newC.length === 1 ? ' is new.' : ' are new.');
    if (goneC.length) text += ' ' + listNames(goneC.map(function (k) { return k.name; })) + (goneC.length === 1 ? ' is removed.' : ' are removed.');
    if (chgC.length) {
      var top = chgC.slice().sort(function (a, b) { return changeScore(b) - changeScore(a) || byName(a, b); })[0];
      var s = top.name + (chgC.length > 1 ? ' changed most' : ' changed') + ' (+' + top.linesAdded + ' -' + top.linesRemoved + ')', g = null;
      changeFacts(idx, top).links.forEach(function (l) { if (!g && l.status === 'added' && l.dir === 'out') g = l; });
      if (g) s += ' and now ' + g.verb + ' ' + listNames(g.described);
      text += ' ' + s + '.';
      if (chgC.length > 1) text += ' ' + count(chgC.length - 1, 'other class', 'other classes') + ' changed.';
    }
    var la = 0, lr = 0;
    idx.classLinks.forEach(function (l) { if (l.status !== 'unchanged' && (inside(l.a, q) || inside(l.b, q))) { if (l.status === 'added') la++; else lr++; } });
    if (la && lr) text += ' ' + count(la, 'dependency', 'dependencies') + ' added, ' + lr + ' removed.';
    else if (la) text += ' ' + count(la, 'dependency', 'dependencies') + ' added.';
    else if (lr) text += ' ' + count(lr, 'dependency', 'dependencies') + ' removed.';
    return text;
  }

  // "a Service with 9 dependencies and 29 methods, 6 of them entry points"
  function anatomyPhrase(c) {
    var deps = c.fields.filter(function (f) { return f.kind === 'dependency'; }).length, other = c.fields.length - deps, m = c.methods.length;
    var eps = c.methods.filter(function (x) { return x.kind === 'endpoint'; }).length;
    var kind = c.role || (c.abstract ? 'abstract class' : typeWord(c)), art = /^[aeiouAEIOU]/.test(kind) ? 'an ' : 'a ';
    var parts = [];
    if (deps) parts.push(count(deps, 'dependency', 'dependencies'));
    if (other) parts.push(count(other, deps ? 'other field' : 'field'));
    if (m) parts.push(count(m, 'method') + (eps ? ', ' + eps + ' of them ' + (eps === 1 ? 'an entry point' : 'entry points') : ''));
    if (!parts.length) return art + kind;
    // "x and y" for two parts, "x, y and z" for three; an entry-point remark stays with the method count
    var text = parts.length === 1 ? parts[0] : parts.slice(0, -1).join(', ') + ' and ' + parts[parts.length - 1];
    return art + kind + ' with ' + text;
  }

  function classSentence(idx, c) {
    var name = c.name, head = name + ': ' + anatomyPhrase(c) + '.';
    if (!hasChanges(idx)) {
      var lo = idx.linksOf[c.id];
      if (lo.out.length || lo['in'].length) head += ' It depends on ' + count(lo.out.length, NOUN.cls, NOUN.clss) + ' and ' + count(lo['in'].length, NOUN.cls + ' depends', NOUN.clss + ' depend') + ' on it.';
      return head;
    }
    if (c.status === 'unchanged') return head + ' Unchanged in this branch.';
    if (c.status === 'removed') return head + ' Removed (' + count(c.lines, 'line') + ').';
    var out = head;
    if (c.status === 'added') {
      out += ' New (' + count(c.lines, 'line') + ').';
      var extra = {}; alsoList(idx, c, 'out').forEach(function (e) { (extra[e.word] = extra[e.word] || []).push(e.cls.name); });
      Object.keys(extra).slice(0, 2).forEach(function (w) { out += ' It also ' + w + ' ' + listNames(extra[w]) + '.'; });
      return out;
    }
    // the size of the change in one sentence; what changed in the calls is in the picture and the panel
    var mc = { added: 0, changed: 0, removed: 0 }, total = 0;
    c.methods.forEach(function (x) { if (mc[x.status] != null) { mc[x.status]++; total++; } });
    var ks = ['added', 'changed', 'removed'].filter(function (k) { return mc[k]; });
    var facts = changeFacts(idx, c), parts = [];
    if (ks.length) parts.push(mc[ks[0]] + ' ' + (total === 1 ? 'method' : 'methods') + ' ' + ks[0] + (ks.length > 1 ? ', ' + ks.slice(1).map(function (k) { return mc[k] + ' ' + k; }).join(', ') : ''));
    var fk = ['added', 'changed', 'removed'].filter(function (k) { return facts.fields[k].length; });
    if (fk.length === 1) { var fn = facts.fields[fk[0]]; parts.push(fn.length === 1 ? 'field ' + fn[0] + ' ' + fk[0] : fn.length + ' fields ' + fk[0]); }
    else if (fk.length) parts.push('fields ' + fk.map(function (k) { return facts.fields[k].length + ' ' + k; }).join(', '));
    if (!parts.length) parts.push(c.linesAdded + ' lines added, ' + c.linesRemoved + ' removed');
    out += ' ' + parts.join('; ').replace(/^./, function (ch) { return ch.toUpperCase(); }) + '.';
    // a dependency the picture does not draw is said here, because nothing else shows it
    facts.links.filter(function (l) { return l.nature === 'other'; }).slice(0, 2).forEach(function (l) { out += ' ' + (l.status === 'added' ? 'Now ' : 'No longer ') + l.verb + ' ' + listNames(l.described) + '.'; });
    return out;
  }

  return {
    BUDGET: BUDGET, MAX_STUBS: MAX_STUBS, LINK_BUDGET: LINK_BUDGET, NATURES: NATURES, nature: nature, natureWord: natureWord, natureVerb: natureVerb, natureGroups: natureGroups, alsoList: alsoList, preciseWords: preciseWords, relatedClasses: relatedClasses, overloadLabels: overloadLabels, paramTypes: paramTypes, callList: callList, MEMBER_BUDGET: MEMBER_BUDGET, GROUPS: GROUPS, anatomy: anatomy, groupOf: groupOf, anatomyPhrase: anatomyPhrase, ESS_NEIGHBOURS: ESS_NEIGHBOURS, RELATIONS: RELATIONS, PHRASES: PHRASES, FLOW: FLOW,
    indexGraph: indexGraph, hasChanges: hasChanges, summarize: summarize, normaliseClass: normaliseClass, kindOf: kindOf, typeWord: typeWord,
    unit: unit, unitHead: unitHead, mergeable: mergeable, startPackage: startPackage, pathTo: pathTo, relName: relName, fullName: fullName, crumbs: crumbs,
    inside: inside, navTarget: navTarget, outline: outline, childOf: childOf, flowRank: flowRank, destinations: destinations,
    packageView: packageView, bigPicture: bigPicture, bigNeighbours: bigNeighbours, isDataClass: isDataClass, DATA_PACKAGES: DATA_PACKAGES, BIG_BUDGET: BIG_BUDGET, layering: layering, arrowLabel: arrowLabel, arrowSentences: arrowSentences, itemName: itemName, countLine: countLine, hintText: hintText,
    sortMethods: sortMethods, groupLinks: groupLinks, changeFacts: changeFacts, essClass: essClass,
    packageSentence: packageSentence, classSentence: classSentence, listNames: listNames, changeScore: changeScore,
    nouns: function () { return NOUN; },
    // an annotation as written in the source: @Service in Java, #[serde] in Rust
    annotation: function (a) { return NOUN === RUST_NOUNS ? '#[' + a + ']' : '@' + a; }
  };
});
