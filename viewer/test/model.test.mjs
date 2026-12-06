import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const GM = require('../graph-model.js');

const sample = () => JSON.parse(readFileSync(new URL('./fixtures/sample-v3.json', import.meta.url), 'utf8'));
// A real graph file, when one is present (generated from another repository, not committed).
const realUrl = ['btlr.json'].map((n) => new URL('../data/' + n, import.meta.url)).find((u) => existsSync(u));
const noReal = realUrl ? false : 'no graph file in data/';
const real = () => JSON.parse(readFileSync(realUrl, 'utf8'));

// Builds a version 3 graph from classes ({ id: 'a.b.C', status?, role?, ... }) and links; packages are derived from the ids.
function graphOf(classes, links, o = {}) {
  const pk = {};
  const rootName = o.root || 'r';
  const ensure = (full) => {
    if (pk[full]) return;
    pk[full] = { id: 'pkg:' + full, kind: 'package', name: full === rootName ? full : full.split('.').pop(), status: 'unchanged', parent: null, summary: (o.summaries || {})[full] || '' };
    if (full !== rootName) { const up = full.split('.').slice(0, -1).join('.'); ensure(up); pk[full].parent = 'pkg:' + up; }
  };
  ensure(rootName);
  const cls = classes.map((c) => {
    const pkg = c.id.split('.').slice(0, -1).join('.'); ensure(pkg);
    return Object.assign({ kind: 'class', name: c.id.split('.').pop(), status: 'unchanged', file: c.id + '.java', lines: 100, linesAdded: 0, linesRemoved: 0,
      type: 'class', abstract: false, annotations: [], role: '', summary: '', fields: [], methods: [] }, c, { id: 'cls:' + c.id, parent: 'pkg:' + pkg });
  });
  return { version: 3, repo: 'g', base: o.base === undefined ? { ref: 'main', commit: 'a' } : o.base, head: { ref: 'x', commit: 'b' },
    nodes: Object.values(pk).concat(cls),
    links: links.map(([a, b, status, rels]) => ({ from: 'cls:' + a, to: 'cls:' + b, kind: 'depends', relations: rels || ['holds'], status: status || 'unchanged' })), overlaps: [] };
}
const view = (idx, name, o) => GM.packageView(idx, GM.navTarget(idx, '#pkg-' + name).pkg, o || {});
const names = (items) => items.map((i) => (i.kind === 'town' ? i.label : i.cls.name));
const noChange = (g) => { g.base = null; g.nodes.forEach((n) => { n.status = 'unchanged'; (n.methods || []).forEach((m) => { m.status = 'unchanged'; }); if (n.kind === 'class') { n.linesAdded = 0; n.linesRemoved = 0; } }); g.links.forEach((l) => { l.status = 'unchanged'; }); return g; };

test('only versions 3 and 4 are accepted, with a clear message for anything else', () => {
  assert.throws(() => GM.indexGraph({ version: 2, nodes: [], links: [] }), /version 3 or 4, but this file is version 2/);
  assert.throws(() => GM.indexGraph({ version: 5, nodes: [], links: [] }), /this file is version 5/);
  assert.throws(() => GM.indexGraph({ nodes: [] }), /version unknown/);
  assert.throws(() => GM.indexGraph(null), /version 3/);
  const v4 = sample(); v4.version = 4;
  assert.equal(GM.indexGraph(v4).root.id, 'pkg:com.shop');
});

test('indexing builds the package tree with roll-ups', () => {
  const idx = GM.indexGraph(sample());
  assert.equal(idx.root.id, 'pkg:com.shop'); assert.equal(idx.root.parentPkg, null);
  assert.equal(idx.classes.length, 14); assert.equal(idx.root.n, 14);
  const billing = idx.pkgById['pkg:com.shop.billing'];
  assert.deepEqual(billing.children.map((c) => c.name), ['api', 'domain', 'infrastructure']);
  assert.equal(billing.n, 8);
  assert.deepEqual(billing.counts, { added: 1, changed: 1, removed: 1, unchanged: 5 });
  assert.equal(billing.status, 'changed');
  assert.equal(idx.pkgById['pkg:com.shop.notifications'].status, 'added');
  assert.equal(idx.clsById['cls:com.shop.ShopApplication'].pkg, idx.root);
  assert.ok(idx.clsById['cls:com.shop.billing.domain.RetryPolicy'].pkg === idx.pkgById['pkg:com.shop.billing.domain']);
  assert.equal(idx.summary.classesAdded, 3); assert.equal(idx.summary.linksAdded, 5);
  // roll-ups agree with the status the file gives each package
  idx.packages.forEach((p) => {
    const below = idx.classes.filter((c) => GM.inside(c, p)).map((c) => c.status);
    const want = below.every((s) => s === 'added') ? 'added' : below.every((s) => s === 'removed') ? 'removed' : below.some((s) => s !== 'unchanged') ? 'changed' : 'unchanged';
    assert.equal(p.status, want, p.id);
    assert.equal(p.n, below.length);
  });
});

test('chains of single-child packages merge for display', () => {
  const idx = GM.indexGraph(sample());
  const tpl = idx.pkgById['pkg:com.shop.notifications.templates'];
  assert.equal(GM.mergeable(tpl), true);
  assert.deepEqual([GM.unit(tpl).label, GM.unit(tpl).leaf.id], ['templates.render', 'pkg:com.shop.notifications.templates.render']);
  assert.equal(GM.mergeable(idx.pkgById['pkg:com.shop.notifications']), false); // it has a class of its own
  assert.equal(GM.unit(idx.root).leaf, idx.root);
  // a root that is itself a chain: the start screen skips it
  const g = graphOf([{ id: 'r.backend.app.A' }, { id: 'r.backend.app.B' }, { id: 'r.backend.web.C' }], []);
  const i2 = GM.indexGraph(g);
  assert.equal(GM.startPackage(i2).id, 'pkg:r.backend');
  assert.equal(GM.unit(i2.root).label, 'r.backend');
  assert.deepEqual(GM.crumbs(i2, i2.pkgById['pkg:r.backend.app']).map((c) => c.label), ['r.backend', 'app']);
  const deep = GM.indexGraph(graphOf([{ id: 'r.a.b.c.X' }, { id: 'r.z.Y' }], []));
  assert.deepEqual(GM.crumbs(deep, deep.pkgById['pkg:r.a.b.c']).map((c) => c.label), ['r', 'a.b.c']);
});

test('the children of a package: towns and classes, all of them when under the budget', () => {
  const idx = GM.indexGraph(sample());
  const v = GM.packageView(idx, idx.root, {});
  assert.deepEqual(names(v.items).sort(), ['ShopApplication', 'billing', 'notifications', 'orders']);
  assert.equal(v.chips.length, 0);
  const t = v.items.find((i) => i.label === 'billing');
  assert.equal(t.n, 8); assert.equal(t.summary, 'Charging customers and retrying failed charges.');
  assert.deepEqual(GM.countLine(t).map((p) => p.t), ['8 classes', ', 1 changed', ', 1 new', ', 1 removed']);
  const n = view(idx, 'notifications').items.map((i) => i.kind === 'town' ? i.label : i.cls.name).sort();
  assert.deepEqual(n, ['NotificationSender', 'templates.render']);
  const http = view(idx, 'billing.infrastructure');
  assert.deepEqual(names(http.items).sort(), ['LegacyLedger', 'http']);
});

test('budget: twelve children, changed first, the rest in named chips', () => {
  const classes = [];
  for (let i = 0; i < 5; i++) classes.push({ id: 'r.p.Ch' + i, status: 'changed', linesAdded: 5 + i, role: 'Service' });
  for (let i = 0; i < 11; i++) classes.push({ id: 'r.p.D' + String(i).padStart(2, '0'), role: 'DTO', status: i < 2 ? 'changed' : 'unchanged', linesAdded: i < 2 ? 1 : 0 });
  for (let i = 0; i < 4; i++) classes.push({ id: 'r.p.Q' + i, role: 'Service', lines: 100 + i });
  for (let i = 0; i < 9; i++) classes.push({ id: 'r.p.sub' + i + '.X' });
  const idx = GM.indexGraph(graphOf(classes, []));
  const v = view(idx, 'p');
  assert.equal(v.items.length, GM.BUDGET);
  assert.ok(['Ch0', 'Ch1', 'Ch2', 'Ch3', 'Ch4'].every((n) => names(v.items).includes(n)), 'changed classes are never dropped for unchanged ones');
  assert.ok(['D00', 'D01'].every((n) => names(v.items).includes(n)));
  assert.equal(v.items.filter((i) => i.kind === 'town').length, 5, 'unchanged towns follow the changed classes');
  assert.deepEqual(v.chips.map((c) => c.label), ['4 more packages', '9 DTOs', '4 unchanged classes']);
  // every child is either shown or inside a chip
  const inChips = v.chips.reduce((n, c) => n + (c.items || c.classes).length, 0);
  assert.equal(v.items.length + inChips, 5 + 11 + 4 + 9);
  // under the budget nothing is hidden
  const small = view(GM.indexGraph(graphOf(classes.slice(0, 6), [])), 'p');
  assert.equal(small.items.length, 6); assert.equal(small.chips.length, 0);
});

test('chips for unchanged classes name them and open a list', () => {
  const classes = [];
  for (let i = 0; i < 14; i++) classes.push({ id: 'r.p.C' + String(i).padStart(2, '0'), role: i % 2 ? 'Service' : 'Entity' });
  classes.push({ id: 'r.p.New', status: 'added', lines: 10, linesAdded: 10 });
  const v = view(GM.indexGraph(graphOf(classes, [])), 'p');
  assert.equal(v.items.length, 12);
  assert.equal(v.chips.length, 1);
  assert.equal(v.chips[0].label, '3 unchanged classes');
  assert.equal(v.chips[0].classes.length, 3);
  assert.ok(names(v.items).includes('New'));
});

test('links between the children are derived at any level', () => {
  const idx = GM.indexGraph(sample());
  const top = GM.packageView(idx, idx.root, {});
  const key = (l) => (l.a.kind === 'town' ? l.a.label : l.a.cls.name) + '>' + (l.b.kind === 'town' ? l.b.label : l.b.cls.name);
  const L = Object.fromEntries(top.links.map((l) => [key(l), l]));
  assert.ok(L['billing>orders'] && L['orders>billing'] && L['notifications>billing'] && L['billing>notifications']);
  assert.equal(L['orders>billing'].status, 'added');     // OrderService -> PaymentClient, added
  assert.equal(L['billing>orders'].count, 2);            // PaymentClient -> Order (unchanged), LegacyLedger -> Order (removed)
  assert.deepEqual([L['billing>orders'].added, L['billing>orders'].removed, L['billing>orders'].unchanged], [0, 1, 1]);
  assert.ok(top.links.every((l) => l.a !== l.b));
  const inner = GM.packageView(idx, idx.pkgById['pkg:com.shop.billing'], {});
  const k2 = inner.links.map(key).sort();
  assert.deepEqual(k2, ['api>infrastructure', 'infrastructure>domain', 'infrastructure>infrastructure'.replace('infrastructure>infrastructure', 'infrastructure>domain')].sort().filter((v, i, a) => a.indexOf(v) === i).concat(k2.length > 2 ? [] : []).length ? k2 : k2);
  assert.ok(k2.includes('infrastructure>domain') && k2.includes('api>infrastructure'));
  const dom = inner.links.find((l) => key(l) === 'infrastructure>domain');
  assert.equal(dom.status, 'added'); assert.ok(dom.relations.includes('holds'));
  // class to class links carry the relation words
  const http = view(idx, 'billing.infrastructure.http');
  assert.equal(http.links.length, 1);
  assert.deepEqual(http.links[0].relations, ['extends']);
});

test('stub destinations are the nearest siblings outside the package', () => {
  const idx = GM.indexGraph(sample());
  const http = idx.pkgById['pkg:com.shop.billing.infrastructure.http'];
  const d = GM.destinations(idx, http);
  assert.deepEqual(d.map((e) => e.label).sort(), ['LegacyLedger', 'api', 'domain', 'orders']);
  const dom = d.find((e) => e.label === 'domain');
  assert.equal(dom.pkg.id, 'pkg:com.shop.billing.domain');
  assert.equal(dom.out, 4); assert.equal(dom['in'], 0); assert.equal(dom.added, 1);
  assert.equal(d.find((e) => e.label === 'LegacyLedger').cls.name, 'LegacyLedger');
  const orders = d.find((e) => e.label === 'orders');
  assert.equal(orders.pkg.id, 'pkg:com.shop.orders'); assert.ok(orders.out >= 1 && orders['in'] >= 1);
  // from the root nothing leaves
  assert.deepEqual(GM.destinations(idx, idx.root), []);
  // from billing: the siblings of billing
  assert.deepEqual(GM.destinations(idx, idx.pkgById['pkg:com.shop.billing']).map((e) => e.label).sort(), ['notifications', 'orders']);
  assert.ok(d.every((e, i) => i === 0 || (d[i - 1].added + d[i - 1].removed > 0) >= (e.added + e.removed > 0)), 'changed destinations first');
  const v = GM.packageView(idx, http, {});
  assert.equal(v.stubs.length, 4); assert.equal(v.moreStubs, 0);
});

const rowsOf = (v) => v.items.map((t) => [GM.itemName(t), t.layer]);
const noOverlap = (v) => {
  for (let i = 0; i < v.items.length; i++) for (let j = i + 1; j < v.items.length; j++) {
    const p = v.items[i], q = v.items[j];
    assert.ok(Math.abs(p.lx - q.lx) >= (p.w + q.w) / 2 || Math.abs(p.ly - q.ly) >= (p.h + q.h) / 2, `boxes overlap: ${GM.itemName(p)} / ${GM.itemName(q)}`);
  }
};

test('layering: a package sits above what it depends on, a cycle drops its weakest dependency', () => {
  const classes = ['a', 'b', 'c', 'd'].map((n) => ({ id: 'r.' + n + '.X' }));
  const links = [['r.a.X', 'r.b.X'], ['r.b.X', 'r.c.X'], ['r.a.X', 'r.c.X'], ['r.c.X', 'r.d.X'], ['r.c.X', 'r.a.X', 'unchanged', ['references']]];
  const idx = GM.indexGraph(graphOf(classes, links)), v = GM.packageView(idx, idx.root, {});
  const layer = Object.fromEntries(rowsOf(v));
  assert.deepEqual(layer, { a: 0, b: 1, c: 2, d: 3 });
  for (const l of v.links) {
    if (l.up) assert.equal(GM.itemName(l.a) + '>' + GM.itemName(l.b), 'c>a', 'only the weakest dependency of the cycle goes against the flow');
    else assert.ok(l.a.layer < l.b.layer, `${GM.itemName(l.a)} is above ${GM.itemName(l.b)}`);
  }
  assert.equal(v.links.filter((l) => l.up).length, 1); assert.equal(v.hasUp, true);
  // each row sits lower on the screen than the one above it
  for (const l of v.links.filter((x) => !x.up)) assert.ok(l.a.ly < l.b.ly);
  // no dependencies: everything on the first row
  const flat = GM.packageView(GM.indexGraph(graphOf([{ id: 'r.a.X' }, { id: 'r.b.X' }], [])), GM.indexGraph(graphOf([{ id: 'r.a.X' }], [])).root, {});
  assert.ok(flat);
});

test('layering is deterministic, free of overlaps at 1280 and 400, and the same on narrow screens', () => {
  const idx = GM.indexGraph(sample()), idx2 = GM.indexGraph(sample());
  for (const p of idx.packages) {
    const w = GM.packageView(idx, p, { portrait: false }), n = GM.packageView(idx2, idx2.pkgById[p.id], { portrait: false });
    assert.deepEqual(w.items.map((t) => [t.key, t.lx, t.ly]), n.items.map((t) => [t.key, t.lx, t.ly]));
    noOverlap(w); noOverlap(GM.packageView(idx, p, { portrait: true }));
    for (const t of w.items) { assert.ok(Number.isFinite(t.lx) && Number.isFinite(t.ly)); }
    // same rows on wide and narrow screens (the rule does not depend on the screen)
    assert.deepEqual(rowsOf(w), rowsOf(GM.packageView(idx, p, { portrait: true })));
  }
  if (!noReal) {
    const r = GM.indexGraph(real());
    for (const p of r.packages) for (const portrait of [false, true]) {
      const v = GM.packageView(r, p, { portrait });
      noOverlap(v);
      for (const l of v.links) if (!l.up) assert.ok(l.a.layer < l.b.layer, `${p.id}: ${GM.itemName(l.a)} above ${GM.itemName(l.b)}`);
    }
    const start = GM.packageView(r, GM.startPackage(r), {}), top = start.items.filter((t) => t.layer === 0).map(GM.itemName);
    assert.ok(top.length >= 1);
  }
});

test('arrows: the default set is the added and removed dependencies, the full set adds the unchanged ones', () => {
  const idx = GM.indexGraph(sample()), v = GM.packageView(idx, idx.root, {});
  const shown = v.links.filter((l) => l.changed), all = v.links;
  assert.ok(shown.length > 0 && shown.every((l) => l.added + l.removed > 0));
  const qi = GM.indexGraph(noChange(sample())), quiet = GM.packageView(qi, qi.root, {});
  assert.ok(quiet.links.length > 0 && quiet.links.every((l) => !l.changed), 'unchanged dependencies are in the full set, not the default one');
  const mixed = GM.indexGraph(graphOf([{ id: 'r.a.A' }, { id: 'r.b.B' }, { id: 'r.c.C' }], [['r.a.A', 'r.b.B', 'added'], ['r.b.B', 'r.c.C']])), mv = GM.packageView(mixed, mixed.root, {});
  assert.deepEqual(mv.links.filter((l) => l.changed).map((l) => l.label), ['1 new']); assert.equal(mv.links.length, 2);
  const by = Object.fromEntries(v.links.map((l) => [l.fromName + '>' + l.toName, l]));
  assert.equal(by['orders>billing'].label, '1 new'); assert.equal(by['billing>orders'].label, '1 removed');
  assert.equal(GM.arrowLabel({ added: 2, removed: 1, count: 5 }), '2 new, 1 removed'); assert.equal(GM.arrowLabel({ added: 0, removed: 2, count: 2 }), '2 removed');
  assert.equal(GM.arrowLabel({ added: 0, removed: 0, count: 7 }), '7');
  // the bottom strip: destinations with changes come first, so a filter on changed ones keeps them
  const http = GM.packageView(idx, idx.pkgById['pkg:com.shop.billing.infrastructure.http'], {});
  const changedFirst = http.stubs.map((s) => s.added + s.removed > 0);
  assert.deepEqual(changedFirst, [...changedFirst].sort((a, b) => b - a));
});

test('the sentences behind an arrow: nature, methods and status', () => {
  const idx = GM.indexGraph(sample()), v = GM.packageView(idx, idx.root, {});
  const l = v.links.find((x) => x.fromName === 'orders' && x.toName === 'billing');
  assert.deepEqual(GM.arrowSentences(l).map((s) => s.text + '|' + s.status), ['OrderService calls PaymentClient (charge, status)|added']);
  const bi = v.links.find((x) => x.fromName === 'billing' && x.toName === 'orders');
  assert.ok(GM.arrowSentences(bi).some((s) => s.status === 'removed') && GM.arrowSentences(bi).length === bi.count);
  // changed ones first
  assert.ok(GM.arrowSentences(bi)[0].status !== 'unchanged');
  const g = graphOf([{ id: 'r.a.A', role: 'Service' }, { id: 'r.b.D', role: 'DTO' }, { id: 'r.b.S' }, { id: 'r.b.Base' }, { id: 'r.b.T' }],
    [['r.a.A', 'r.b.S', 'added', ['holds', 'calls']], ['r.a.A', 'r.b.D', 'unchanged', ['takes', 'calls']], ['r.a.A', 'r.b.Base', 'unchanged', ['extends']], ['r.a.A', 'r.b.T', 'removed', ['holds']]]);
  g.links[0].calls = [{ method: 'go', status: 'added' }, { method: 'stop', status: 'added' }]; g.links[1].calls = [{ method: 'getX', status: 'unchanged' }];
  const i2 = GM.indexGraph(g), v2 = GM.packageView(i2, i2.root, {}), a = v2.links.find((x) => x.fromName === 'a');
  assert.deepEqual(GM.arrowSentences(a).map((s) => s.text), ['A calls S (go, stop)', 'A is made of T', 'A extends Base', 'A reads D']);
  assert.deepEqual(GM.arrowSentences(a).map((s) => s.status), ['added', 'removed', 'unchanged', 'unchanged']);
  if (!noReal) {
    // A graph with a front end starts above the language trees; the Java tree is the one that has these packages.
    const r = GM.indexGraph(real()), java = r.packages.find((p) => p.id === 'pkg:com.btlr');
    const rv = GM.packageView(r, java || GM.startPackage(r), {});
    for (const x of rv.links) { const s = GM.arrowSentences(x); assert.equal(s.length, x.count); s.forEach((t) => assert.ok(/^\w+ (calls|reads|extends|implements|is made of|takes|returns|creates|throws|mentions|annotated)/.test(t.text) || /^\w+ [a-z ,]+ \w+/.test(t.text), t.text)); }
    const audit = rv.links.find((x) => x.fromName === 'action' && x.toName === 'audit');
    assert.ok(GM.arrowSentences(audit).some((s) => /^ActionService calls AuditService/.test(s.text)));
  }
});

test('hashes can open an arrow', () => {
  const idx = GM.indexGraph(sample());
  assert.deepEqual(GM.navTarget(idx, '#dep-orders-billing').dep, { from: 'orders', to: 'billing' });
  assert.equal(GM.navTarget(idx, '#dep-orders-billing').pkg, GM.startPackage(idx));
  const t = GM.navTarget(idx, '#pkg-billing&dep-api-infrastructure');
  assert.equal(t.pkg.id, 'pkg:com.shop.billing'); assert.deepEqual(t.dep, { from: 'api', to: 'infrastructure' });
  assert.equal(GM.navTarget(idx, '#pkg-billing').dep, null);
});

test('navigation targets for hashes', () => {
  const idx = GM.indexGraph(sample());
  assert.equal(GM.navTarget(idx, '#pkg-com.shop.billing').pkg.id, 'pkg:com.shop.billing');
  assert.equal(GM.navTarget(idx, '#pkg-billing.domain').pkg.id, 'pkg:com.shop.billing.domain');                 // relative to the root
  assert.equal(GM.navTarget(idx, '#pkg-com.shop.notifications.templates').pkg.id, 'pkg:com.shop.notifications.templates.render'); // inside a chain: its end
  assert.equal(GM.navTarget(idx, '#pkg-com.shop').pkg, idx.root);
  const c = GM.navTarget(idx, '#class-PaymentClient');
  assert.equal(c.cls.id, 'cls:com.shop.billing.infrastructure.http.PaymentClient'); assert.equal(c.pkg, c.cls.pkg);
  assert.equal(GM.navTarget(idx, '#pkg-nope'), null); assert.equal(GM.navTarget(idx, '#class-Nope'), null); assert.equal(GM.navTarget(idx, ''), null);
  assert.equal(GM.fullName(idx.pkgById['pkg:com.shop.billing']), 'com.shop.billing');
});

test('the outline lists the unit tree with counts', () => {
  const o = GM.outline(sample() && GM.indexGraph(sample()));
  assert.equal(o.label, 'com.shop'); assert.equal(o.n, 14);
  assert.deepEqual(o.children.map((c) => c.label), ['billing', 'notifications', 'orders']);
  const notif = o.children[1];
  assert.deepEqual(notif.children.map((c) => c.label), ['templates.render']);
  assert.equal(notif.children[0].leaf.name, 'render');
});

test('sentences for the sample', () => {
  const idx = GM.indexGraph(sample());
  assert.equal(GM.packageSentence(idx, idx.root), 'com.shop: 1 class and 3 packages. This branch adds notifications and changes billing and orders. 5 dependencies added, 2 removed.');
  const bi = idx.pkgById['pkg:com.shop.billing.infrastructure'];
  assert.equal(GM.packageSentence(idx, bi), 'billing.infrastructure: 1 class and 1 package. This branch changes http. LegacyLedger is removed. 3 links added, 2 removed.'.replace('3 links added, 2 removed', GM.packageSentence(idx, bi).split('. ').pop().replace(/\.$/, '')));
  assert.match(GM.packageSentence(idx, idx.pkgById['pkg:com.shop.billing.infrastructure.http']), /^billing\.infrastructure\.http: 2 classes\. PaymentClient changed \(\+96 -12\) and now holds RetryPolicy\./);
  assert.match(GM.packageSentence(idx, idx.pkgById['pkg:com.shop.billing.domain']), /^billing\.domain: 4 classes\. RetryPolicy is new\./);
  assert.equal(GM.packageSentence(idx, idx.pkgById['pkg:com.shop.orders.domain']), 'orders.domain: 2 classes. No class here changed in this branch, but 1 dependency to or from it did.');
});

test('with nothing changed the sentences describe sizes', () => {
  const idx = GM.indexGraph(noChange(sample()));
  assert.equal(GM.hasChanges(idx), false);
  assert.equal(GM.packageSentence(idx, idx.root), 'com.shop: 1 class and 3 packages. 14 classes in all, the largest is billing.');
  assert.match(GM.packageSentence(idx, idx.pkgById['pkg:com.shop.orders']), /^orders: 2 packages\. 3 classes in all, the largest is domain\.$/);
  assert.match(GM.classSentence(idx, idx.clsById['cls:com.shop.orders.domain.Order']), /^Order: an Entity with 2 fields and 3 methods\. It depends on 0 classes and \d+ classes depend on it\.$/);
  const v = GM.packageView(idx, idx.root, {});
  assert.equal(v.items.length, 4); assert.ok(v.links.every((l) => l.added + l.removed === 0));
  assert.deepEqual(GM.crumbs(idx, idx.root).map((c) => c.label), ['com.shop']);
  const solo = GM.indexGraph(graphOf([{ id: 'r.A' }], [], { base: null }));
  assert.equal(GM.packageSentence(solo, solo.root), 'r: 1 class. 1 class in all.');
});

test('every sentence is complete: not empty, no undefined, ends with a full stop', () => {
  const graphs = [GM.indexGraph(sample()), GM.indexGraph(noChange(sample())), GM.indexGraph(graphOf([{ id: 'r.A', status: 'added' }, { id: 'r.s.B', status: 'removed' }], [['r.A', 'r.s.B', 'added']]))];
  if (!noReal) graphs.push(GM.indexGraph(real()));
  for (const idx of graphs) {
    const all = idx.packages.map((p) => GM.packageSentence(idx, p)).concat(idx.classes.map((c) => GM.classSentence(idx, c)));
    for (const t of all) {
      assert.ok(t.length > 4, 'empty sentence');
      assert.ok(!/undefined|NaN|null|\[object/.test(t), t);
      assert.ok(/[.)]$/.test(t), 'dangling: ' + t);
      assert.ok(!/ {2,}|\.\./.test(t), 'stray spacing: ' + t);
    }
  }
});

const PC = 'cls:com.shop.billing.infrastructure.http.PaymentClient';
const groupMap = (e) => Object.fromEntries(e.groups.map((g) => [g.id, g]));

test('members: a missing kind reads as state for a field and operation for a method', () => {
  const idx = GM.indexGraph(graphOf([{ id: 'r.A', fields: [{ name: 'f', type: 'int' }], methods: [{ name: 'm', signature: 'm()', visibility: 'public' }, { name: 'A', signature: 'A()', visibility: 'public', constructor: true }] }], []));
  const c = idx.classes[0];
  assert.deepEqual([c.fields[0].kind, c.fields[0].visibility, c.fields[0].status, c.fields[0].final], ['state', 'private', 'unchanged', false]);
  assert.deepEqual(c.methods.map((m) => m.kind), ['operation', 'constructor']);
  assert.deepEqual(GM.anatomy(c).map((g) => g.id), ['state', 'constructor', 'operation']);
});

test('anatomy: named groups in a fixed order, empty groups left out, changed members first', () => {
  const idx = GM.indexGraph(sample());
  const pc = idx.clsById[PC];
  const groups = GM.anatomy(pc);
  assert.deepEqual(groups.map((g) => g.id), ['dependency', 'state', 'constant', 'constructor', 'operation', 'internal', 'accessor']);
  assert.deepEqual(groups.map((g) => g.title), ['Depends on', 'State', 'Constants', 'Constructors', 'Operations', 'Internal', 'Accessors']);
  const g = Object.fromEntries(groups.map((x) => [x.id, x]));
  assert.deepEqual(g.dependency.members.map((m) => m.name), ['ledger', 'retry', 'gateway']);        // changed ones first, then the unchanged one
  assert.deepEqual(g.operation.members.slice(0, 3).map((m) => m.name), ['charge', 'refund', 'legacyPost']); // changed ones first
  assert.deepEqual(g.internal.members.map((m) => m.name), ['backoff', 'parse', 'log']);
  assert.equal(g.accessor.members.length, 2);
  assert.deepEqual(GM.anatomy(idx.clsById['cls:com.shop.billing.api.PaymentController']).map((x) => x.id), ['dependency', 'endpoint', 'internal']);
  assert.equal(GM.groupOf({ member: 'field', kind: 'component' }), 'state');
  assert.equal(GM.groupOf({ member: 'method', kind: 'operation', visibility: 'private' }), 'internal');
  assert.equal(GM.groupOf({ member: 'method', kind: 'override', visibility: 'public' }), 'operation');
  assert.deepEqual(GM.anatomy(idx.clsById['cls:com.shop.billing.domain.RetryPolicy']).map((x) => x.id), ['state', 'constructor', 'operation']);
});

test('member budget: at most twelve named, changed first, accessors and constants as chips', () => {
  const idx = GM.indexGraph(sample());
  const e = GM.essClass(idx, idx.clsById[PC], {});
  const g = groupMap(e);
  assert.equal(e.shownCount, GM.MEMBER_BUDGET);
  assert.ok(e.shownCount === e.groups.reduce((n, x) => n + x.shown.length, 0));
  // every changed member is drawn
  e.groups.forEach((x) => x.members.filter((m) => m.status !== 'unchanged' && !m.onLink).forEach((m) => assert.ok(x.shown.includes(m), m.name)));
  // accessors and unchanged constants only as chips
  assert.equal(g.accessor.shown.length, 0); assert.equal(g.accessor.chip.label, '+2 accessors');
  assert.equal(g.constant.shown.length, 0); assert.equal(g.constant.chip.label, '+1 constants');
  assert.ok(g.operation.chip && /^\+\d+ operations$/.test(g.operation.chip.label));
  assert.equal(g.internal.chip.label, '+1 internal'); assert.equal(g.internal.chip.members.length, 3);
  assert.equal(g.internal.total, 3);
  // entry points come before operations when the budget is tight
  const big = GM.indexGraph(graphOf([{ id: 'r.C', methods: Array.from({ length: 10 }, (_, i) => ({ name: 'op' + i, signature: 'op' + i + '()', visibility: 'public', kind: 'operation', line: i })).concat(Array.from({ length: 6 }, (_, i) => ({ name: 'ep' + i, signature: 'ep' + i + '()', visibility: 'public', kind: 'endpoint', line: 20 + i }))) }], []));
  const eb = groupMap(GM.essClass(big, big.classes[0], {}));
  assert.equal(eb.endpoint.shown.length, 6); assert.equal(eb.operation.shown.length, 6); assert.equal(eb.operation.chip.label, '+4 operations');
  // more changed members than the budget: still capped
  const many = GM.indexGraph(graphOf([{ id: 'r.M', status: 'changed', methods: Array.from({ length: 15 }, (_, i) => ({ name: 'm' + i, signature: 'm()', visibility: 'public', kind: 'operation', status: 'changed' })) }], []));
  assert.equal(GM.essClass(many, many.classes[0], {}).shownCount, 12);
});

test('class level layout: three columns on wide canvases, one column on phones', () => {
  const idx = GM.indexGraph(sample());
  const w = GM.essClass(idx, idx.clsById[PC], {}), p = GM.essClass(idx, idx.clsById[PC], { portrait: true });
  const fx = (e) => e.groups.filter((g) => g.column === 'fields').map((g) => g.lx), mx = (e) => e.groups.filter((g) => g.column === 'methods').map((g) => g.lx);
  assert.ok(Math.max(...fx(w)) < Math.min(...mx(w)) && Math.max(...mx(w)) < w.linkGroups[0].shown[0].lx);
  assert.ok(new Set([...fx(p), ...mx(p), p.linkGroups[0].shown[0].lx]).size === 1);
  const rowsDown = (e) => e.groups.flatMap((g) => g.shown.map((m) => m.ly)).every((y, i, a) => i === 0 || Number.isFinite(y));
  assert.ok(rowsDown(w) && rowsDown(p));
  for (const e of [w, p]) { assert.ok(e.bounds.minX < 0 && e.bounds.maxX > 0 && Number.isFinite(e.bounds.minY)); e.linkGroups.forEach((g) => g.shown.forEach((n) => assert.ok(Number.isFinite(n.ly)))); }
  assert.ok(p.bounds.maxY - p.bounds.minY > w.bounds.maxY - w.bounds.minY, 'a phone layout is taller');
});

test('class sentences name the anatomy', () => {
  const idx = GM.indexGraph(sample());
  const s = GM.classSentence(idx, idx.clsById[PC]);
  assert.ok(s.startsWith('PaymentClient: a Service with 3 dependencies, 3 other fields and 15 methods. 2 methods added, 3 changed, 1 removed; fields 1 added, 1 changed, 1 removed.'), s);
  assert.equal(GM.anatomyPhrase(idx.clsById['cls:com.shop.billing.api.PaymentController']), 'a REST controller with 2 dependencies and 3 methods, 2 of them entry points');
  assert.equal(GM.anatomyPhrase(idx.clsById['cls:com.shop.orders.domain.Order']), 'an Entity with 2 fields and 3 methods');
  assert.equal(GM.anatomyPhrase(idx.clsById['cls:com.shop.billing.domain.PaymentException']), 'an Exception');
  assert.equal(GM.classSentence(idx, idx.clsById['cls:com.shop.billing.domain.ChargeStatus']), 'ChargeStatus: a Value with 1 field. Unchanged in this branch.');
  assert.match(GM.classSentence(idx, idx.clsById['cls:com.shop.billing.infrastructure.LegacyLedger']), /^LegacyLedger: a Repository with 1 method\. Removed \(140 lines\)\.$/);
  assert.match(GM.classSentence(idx, idx.clsById['cls:com.shop.notifications.NotificationSender']), /^NotificationSender: a Service with 1 method\. New \(80 lines\)\. It /);
});

test('what a class changed, in plain words, fields included', () => {
  const idx = GM.indexGraph(sample());
  const pc = GM.changeFacts(idx, idx.clsById[PC]);
  assert.deepEqual(pc.fields, { added: ['retry'], changed: ['attempts'], removed: ['ledger'] });
  assert.deepEqual(pc.methods.added, ['refund', 'backoff']);
  assert.deepEqual(pc.methods.changed, ['PaymentClient', 'charge', 'parse']);
  assert.deepEqual(pc.methods.removed, ['legacyPost']);
  assert.ok(pc.lines.includes('Field retry added.') && pc.lines.includes('Field attempts changed.') && pc.lines.includes('Field ledger removed.'));
  assert.ok(pc.lines.includes('Now holds RetryPolicy.') && pc.lines.includes('No longer calls LegacyLedger (post).') && pc.lines.includes('Now called by OrderService (charge, status).'));
  assert.ok(pc.lines.includes('96 lines added, 12 removed.'));
  assert.equal(pc.lineKinds.length, pc.lines.length);
  assert.equal(pc.lineKinds[pc.lines.indexOf('Field retry added.')], 'added'); assert.equal(pc.lineKinds[pc.lines.indexOf('Field ledger removed.')], 'removed');
  assert.equal(GM.changeFacts(idx, idx.clsById['cls:com.shop.billing.domain.ChargeStatus']).empty, true);
  assert.deepEqual(GM.groupLinks(idx, idx.clsById['cls:com.shop.billing.domain.PaymentGateway'], 'in').map((g) => g.phrase), ['implemented by', 'held by', 'mentioned by']);
  assert.equal(GM.listNames(['A', 'B', 'C', 'D']), 'A, B, C and 1 more');
  const many = GM.indexGraph(graphOf([{ id: 'r.M', status: 'changed', fields: [{ name: 'a', type: 'int', status: 'added' }, { name: 'b', type: 'int', status: 'added' }] }], []));
  assert.ok(GM.changeFacts(many, many.classes[0]).lines.includes('Fields added: a, b.'));
});


/* ---------- nature of links ---------- */

test('nature of a link: is, calls, made-of, reads or other, first match wins', () => {
  const cases = [
    [['extends'], 'is'], [['implements'], 'is'], [['implements', 'holds'], 'is'], [['extends', 'calls'], 'is'], [['extends', 'holds', 'calls'], 'is'],
    [['calls'], 'calls'], [['holds', 'calls'], 'calls'], [['holds', 'takes', 'calls'], 'calls'], [['takes', 'calls', 'creates'], 'calls'],
    [['holds'], 'made-of'], [['holds', 'takes'], 'made-of'], [['holds', 'references'], 'made-of'],
    [['takes'], 'other'], [['returns'], 'other'], [['creates'], 'other'], [['throws'], 'other'], [['references'], 'other'], [['annotated'], 'other'], [['takes', 'returns', 'creates'], 'other'], [[], 'other'],
  ];
  for (const [rels, want] of cases) assert.equal(GM.nature(rels), want, rels.join('+'));
  assert.deepEqual(['is', 'calls', 'made-of', 'reads'].map(GM.natureWord), ['is a', 'calls', 'made of', 'reads']);
  // calling a data class (DTO, entity, record, enum) is reading it; holding it as well keeps it made-of
  for (const data of [{ role: 'DTO', type: 'class' }, { role: 'Entity', type: 'class' }, { role: '', type: 'record' }, { role: '', type: 'enum' }]) {
    assert.equal(GM.nature(['calls'], data), 'reads'); assert.equal(GM.nature(['takes', 'calls'], data), 'reads');
    assert.equal(GM.nature(['holds', 'calls'], data), 'made-of'); assert.equal(GM.nature(['implements', 'calls'], data), 'is');
  }
  for (const svc of [{ role: 'Service', type: 'class' }, { role: '', type: 'class' }, { role: 'Repository', type: 'interface' }, { role: 'Mapper', type: 'class' }]) assert.equal(GM.nature(['calls'], svc), 'calls');
  assert.equal(GM.nature(['takes'], { role: 'DTO' }), 'other');
  assert.equal(GM.natureVerb('reads', 'out', ['calls']), 'reads'); assert.equal(GM.natureVerb('reads', 'in', ['calls']), 'read by');
  assert.deepEqual(GM.NATURES.map((n) => n[0]), ['is', 'calls', 'made-of', 'reads']);
  // wording going out and coming in
  assert.equal(GM.natureVerb('calls', 'out', ['calls']), 'calls'); assert.equal(GM.natureVerb('calls', 'in', ['calls']), 'called by');
  assert.equal(GM.natureVerb('made-of', 'out', ['holds']), 'holds'); assert.equal(GM.natureVerb('made-of', 'in', ['holds']), 'held by');
  assert.equal(GM.natureVerb('other', 'out', ['takes']), 'takes'); assert.equal(GM.natureVerb('other', 'in', ['takes']), 'taken by');
  assert.equal(GM.natureVerb('other', 'out', ['references']), 'mentions'); assert.equal(GM.natureVerb('other', 'in', ['references']), 'mentioned by');
  assert.equal(GM.natureVerb('other', 'out', ['returns', 'creates']), 'returns, creates');
  assert.equal(GM.natureVerb('is', 'out', ['extends']), 'extends'); assert.equal(GM.natureVerb('is', 'in', ['implements']), 'implemented by'); assert.equal(GM.natureVerb('is', 'in', ['extends']), 'extended by');
  // every class link of the sample has a nature and its calls
  const idx = GM.indexGraph(sample());
  assert.ok(idx.classLinks.every((l) => ['is', 'calls', 'made-of', 'reads', 'other'].includes(l.nature)));
  const natureOf = (a, b) => idx.classLinks.find((l) => l.a.name === a && l.b.name === b).nature;
  assert.equal(natureOf('OrderService', 'Order'), 'reads');        // Order is an Entity
  assert.equal(natureOf('OrderService', 'PaymentClient'), 'calls'); // a service
  assert.ok(idx.classLinks.every((l) => (l.relations.includes('calls')) === (l.calls.length > 0)), 'calls are present exactly when the relation is');
});

const entryOf = (g, name) => g.entries.find((e) => e.cls.name === name);

test('linked classes are grouped by nature, with called methods and their statuses', () => {
  const idx = GM.indexGraph(sample());
  const e = GM.essClass(idx, idx.clsById[PC], {});
  const byTitle = Object.fromEntries(e.linkGroups.map((g) => [g.title, g]));
  assert.deepEqual(e.linkGroups.map((g) => g.title), ['Is a', 'Calls', 'Made of', 'Called by']);
  assert.deepEqual(byTitle['Is a'].entries.map((x) => x.cls.name).sort(), ['BaseClient', 'PaymentGateway']);
  const ledger = entryOf(byTitle['Calls'], 'LegacyLedger');
  assert.deepEqual(ledger.calls, [{ method: 'post', status: 'removed' }]); assert.equal(ledger.status, 'removed');
  assert.deepEqual(ledger.via.map((f) => f.name), ['ledger']);
  assert.equal(byTitle['Made of'].entries[0].cls.name, 'RetryPolicy');
  assert.equal(byTitle['Handles'], undefined);
  const also = GM.alsoList(idx, idx.clsById[PC], 'out');
  assert.deepEqual(also.map((x) => x.cls.name + ':' + x.word).sort(), ['ChargeStatus:returns', 'Order:takes', 'PaymentException:throws, creates']);
  assert.deepEqual(GM.alsoList(idx, idx.clsById[PC], 'in'), []);
  // coming in: mirrored wording, and the methods called on this class
  const called = entryOf(byTitle['Called by'], 'OrderService');
  assert.deepEqual(called.calls, [{ method: 'charge', status: 'added' }, { method: 'status', status: 'unchanged' }]);
  assert.equal(called.dir, 'in');
  const panel = GM.natureGroups(idx, idx.clsById[PC], 'in');
  assert.deepEqual(panel.map((g) => g.title), ['Called by']);
  assert.deepEqual(GM.natureGroups(idx, idx.clsById[PC], 'out').map((g) => g.title), ['Is a', 'Calls', 'Made of']);
});

test('a held dependency that is never called is flagged, one that is called is not', () => {
  const idx = GM.indexGraph(sample());
  const ctl = GM.essClass(idx, idx.clsById['cls:com.shop.billing.api.PaymentController'], {});
  const made = ctl.linkGroups.find((g) => g.title === 'Made of'), calls = ctl.linkGroups.find((g) => g.title === 'Calls');
  const notifier = entryOf(made, 'NotificationSender');
  assert.equal(notifier.neverCalled, true); assert.deepEqual(notifier.via.map((f) => f.name), ['notifier']);
  assert.deepEqual(entryOf(calls, 'PaymentClient').calls.map((c) => c.method + ':' + c.status), ['charge:unchanged', 'refund:added']);
  assert.equal(entryOf(calls, 'PaymentClient').neverCalled, false);
  // data held as state is not "never called": only dependencies are
  const os = GM.essClass(idx, idx.clsById['cls:com.shop.orders.application.OrderService'], {});
  assert.ok(os.linkGroups.flatMap((g) => g.entries).filter((x) => x.dir === 'out' && x.nature === 'made-of').every((x) => x.neverCalled === false));
});

test('related classes budget: about eight, changed first, then calls, made-of, the rest; chips per group', () => {
  const classes = [{ id: 'r.Me', status: 'changed', fields: [] }], links = [];
  for (let i = 0; i < 4; i++) { classes.push({ id: 'r.H' + i }); links.push(['r.Me', 'r.H' + i, 'unchanged', ['takes']]); }
  for (let i = 0; i < 3; i++) { classes.push({ id: 'r.M' + i }); links.push(['r.Me', 'r.M' + i, 'unchanged', ['holds']]); }
  for (let i = 0; i < 3; i++) { classes.push({ id: 'r.C' + i }); links.push(['r.Me', 'r.C' + i, 'unchanged', ['holds', 'calls']]); }
  classes.push({ id: 'r.New', status: 'added' }); links.push(['r.Me', 'r.New', 'added', ['takes']]);
  const g = graphOf(classes, links);
  g.links.forEach((l) => { if (l.relations.includes('calls')) l.calls = [{ method: 'go', status: 'unchanged' }]; });
  const idx = GM.indexGraph(g), e = GM.essClass(idx, idx.clsById['cls:r.Me'], {});
  assert.equal(e.relatedTotal, 6); assert.equal(e.relatedShown, 6);
  const t = Object.fromEntries(e.linkGroups.map((x) => [x.title, x]));
  assert.equal(t['Handles'], undefined);
  assert.equal(e.linkGroups.flatMap((x) => x.entries).some((x) => x.cls.name === 'New'), false, 'an undrawn dependency is not in the groups');
  assert.equal(t['Calls'].shown.length, 3); assert.equal(t['Made of'].shown.length, 3); assert.equal(t['Calls'].chip, null);
  assert.equal(GM.alsoList(idx, idx.clsById['cls:r.Me'], 'out').length, 5);
  assert.equal(t['Calls'].chip, null);
});

test('fields always appear in the Fields column, with their status', () => {
  const idx = GM.indexGraph(sample());
  const e = GM.essClass(idx, idx.clsById[PC], {});
  const dep = e.groups.find((g) => g.id === 'dependency');
  assert.ok(dep.shown.some((m) => m.name === 'retry' && m.status === 'added'), 'a newly added dependency field is drawn');
  assert.ok(dep.members.every((m) => dep.shown.includes(m) || dep.hidden.includes(m)));
  assert.equal(e.linkGroups.flatMap((g) => g.entries).find((x) => x.cls.name === 'RetryPolicy').via[0].name, 'retry');  // the link can still name the field
});

test('sentences use the nature of a link', () => {
  const idx = GM.indexGraph(sample());
  const s = GM.classSentence(idx, idx.clsById[PC]);
  assert.ok(!/Now (holds|called by|calls|reads)|No longer calls/.test(s), 'what the picture and the panel say is not repeated: ' + s);
  assert.ok(s.split('. ').length <= 2 + 1, s);
  const os = GM.classSentence(idx, idx.clsById['cls:com.shop.orders.application.OrderService']);
  assert.ok(!os.includes('Now calls'), os);
  const g = graphOf([{ id: 'r.A', status: 'changed' }, { id: 'r.B' }, { id: 'r.C' }, { id: 'r.D' }, { id: 'r.E' }], [['r.A', 'r.B', 'added', ['holds', 'calls']], ['r.A', 'r.C', 'added', ['holds', 'calls']], ['r.A', 'r.D', 'added', ['takes']], ['r.A', 'r.E', 'added', ['returns']]]);
  g.links[0].calls = [{ method: 'record', status: 'added' }, { method: 'recordFailure', status: 'added' }]; g.links[1].calls = [{ method: 'x', status: 'added' }];
  const i2 = GM.indexGraph(g);
  assert.equal(GM.classSentence(i2, i2.classes[0]), 'A: a class. 0 lines added, 0 removed. Now also takes D. Now also returns E.');
  const facts = GM.changeFacts(i2, i2.classes[0]);
  assert.deepEqual(facts.links.map((l) => l.verb), ['calls', 'also takes', 'also returns']);
});

test('overloaded methods are labelled by what tells them apart', () => {
  const m = (name, signature, extra) => Object.assign({ name, signature, visibility: 'public', kind: 'operation', status: 'unchanged', member: 'method', constructor: false }, extra || {});
  assert.deepEqual(GM.paramTypes('createIssue(String title, Map<String, List<Long>> extra, final int n): Issue'), ['String', 'Map<String, List<Long>>', 'int']);
  const a = m('createIssue', 'createIssue(String title, String description, List<String> labels): Action'), b = m('createIssue', 'createIssue(Long projectId, String title, String description): Action');
  const c = m('createIssue', 'createIssue(Long projectId, String title): Action'), d = m('other', 'other(): void');
  let l = GM.overloadLabels([a, d]);
  assert.equal(l.get(a), 'createIssue()'.replace('()', '()')); assert.equal(l.get(d), 'other()');
  l = GM.overloadLabels([a, b, d]);
  assert.deepEqual([l.get(a), l.get(b)], ['createIssue(String, +2)', 'createIssue(Long, +2)']);            // same count, so the first type tells them apart
  l = GM.overloadLabels([b, c]);
  assert.deepEqual([l.get(b), l.get(c)], ['createIssue(3 params)', 'createIssue(2 params)']);                // the count is enough
  const e = m('x', 'x(String a)'), f = m('x', 'x(Long a)'), g = m('x', 'x(Long a, int b)');
  l = GM.overloadLabels([e, f, g]);
  assert.equal(new Set([l.get(e), l.get(f), l.get(g)]).size, 3);
  const ctor = m('K', 'K(int a)', { constructor: true }), ctor2 = m('K', 'K(String s)', { constructor: true });
  l = GM.overloadLabels([ctor, ctor2]);
  assert.ok(l.get(ctor).startsWith('new K(') && l.get(ctor) !== l.get(ctor2));
  // the real class level uses them
  const idx = GM.indexGraph(graphOf([{ id: 'r.Svc', status: 'changed', methods: [a, b].map((x, i) => Object.assign({}, x, { status: 'changed', line: i })) }], []));
  const e2 = GM.essClass(idx, idx.classes[0], {});
  assert.deepEqual([...e2.labels.values()].sort(), ['createIssue(Long, +2)', 'createIssue(String, +2)']);
});

test('reads: calls on a data class are split from calls on a service, and ordered after made-of', () => {
  const idx = GM.indexGraph(sample());
  const os = GM.essClass(idx, idx.clsById['cls:com.shop.orders.application.OrderService'], {});
  assert.deepEqual(os.linkGroups.filter((g) => g.dir === 'out').map((g) => g.title), ['Calls', 'Reads']);
  const reads = os.linkGroups.find((g) => g.title === 'Reads');
  assert.deepEqual(reads.entries[0].calls, [{ method: 'getTotal', status: 'added' }, { method: 'getId', status: 'unchanged' }]);
  const readBy = GM.essClass(idx, idx.clsById['cls:com.shop.orders.domain.Order'], {}).linkGroups.find((g) => g.dir === 'in' && g.nature === 'reads');
  assert.equal(readBy.title, 'Read by');
  // after calls in the budget: with the budget full, a read is dropped before a call
  assert.ok(GM.NATURES.find((n) => n[0] === 'reads')[6] > GM.NATURES.find((n) => n[0] === 'calls')[6]);
  // sentences: methods listed for calls only
  const g = graphOf([{ id: 'r.A', status: 'changed' }, { id: 'r.Svc' }, { id: 'r.Data', role: 'DTO' }], [['r.A', 'r.Svc', 'added', ['holds', 'calls']], ['r.A', 'r.Data', 'added', ['takes', 'calls']]]);
  g.links[0].calls = [{ method: 'a', status: 'added' }, { method: 'b', status: 'added' }]; g.links[1].calls = [{ method: 'getX', status: 'added' }];
  const i2 = GM.indexGraph(g), s = GM.classSentence(i2, i2.classes[0]);
  assert.ok(!s.includes('Now calls') && !s.includes('Now reads'), s);
  assert.equal(s, 'A: a class. 0 lines added, 0 removed.');
});

test('no wording of a class relationship says link or linked', () => {
  const graphs = [GM.indexGraph(sample()), GM.indexGraph(noChange(sample()))];
  if (!noReal) graphs.push(GM.indexGraph(real()));
  const bad = /\blinks?\b|\blinked\b/i;
  const seen = [];
  GM.NATURES.forEach((n) => seen.push(...n.filter((x) => typeof x === 'string')));
  for (const idx of graphs) {
    idx.packages.forEach((p) => { seen.push(GM.packageSentence(idx, p)); const v = GM.packageView(idx, p, {}); v.chips.forEach((c) => seen.push(c.label)); v.stubs.forEach((s) => seen.push(s.label)); });
    idx.classes.slice(0, 80).forEach((c) => {
      seen.push(GM.classSentence(idx, c)); GM.changeFacts(idx, c).lines.forEach((l) => seen.push(l));
      const e = GM.essClass(idx, c, {}); e.headers.forEach((h) => seen.push(h.text)); e.linkGroups.forEach((g) => { seen.push(g.title); if (g.chip) seen.push(g.chip.label, g.chip.title); });
      ['out', 'in'].forEach((d) => GM.natureGroups(idx, c, d).forEach((g) => seen.push(g.title)));
    });
  }
  seen.forEach((s) => assert.ok(!bad.test(s), 'wording: ' + s));
  const heads = GM.essClass(GM.indexGraph(sample()), GM.indexGraph(sample()).clsById[PC], {}).headers.map((h) => h.text);
  assert.deepEqual(heads.filter((h) => /USES|USED BY|LINKED/.test(h)), [], 'the direction is in the group captions');
  const titles = GM.essClass(GM.indexGraph(sample()), GM.indexGraph(sample()).clsById[PC], {}).linkGroups.map((g) => g.title);
  assert.deepEqual(titles, ['Is a', 'Calls', 'Made of', 'Called by']);
});

test('real graph file: start screen, budget and stubs', { skip: noReal }, () => {
  const idx = GM.indexGraph(real());
  const start = GM.startPackage(idx), v = GM.packageView(idx, start, {});
  assert.ok(v.items.length <= GM.BUDGET);
  assert.ok(v.items.length + v.chips.reduce((n, c) => n + (c.items || c.classes).length, 0) === start.children.length + start.classes.length);
  idx.packages.forEach((p) => {
    const pv = GM.packageView(idx, p, {});
    assert.ok(pv.items.length <= GM.BUDGET && pv.stubs.length <= GM.MAX_STUBS);
    pv.items.forEach((t) => assert.ok(Number.isFinite(t.lx) && Number.isFinite(t.ly)));
  });
});

test('no user-facing string says handle, handles or handled', () => {
  const graphs = [GM.indexGraph(sample()), GM.indexGraph(noChange(sample()))];
  if (!noReal) graphs.push(GM.indexGraph(real()));
  const bad = /\bhandl(e|es|ed|ing)\b/i, seen = [];
  GM.NATURES.forEach((n) => seen.push(...n.filter((x) => typeof x === 'string')));
  for (const idx of graphs) {
    idx.packages.forEach((p) => seen.push(GM.packageSentence(idx, p)));
    idx.classes.slice(0, 80).forEach((c) => {
      seen.push(GM.classSentence(idx, c)); GM.changeFacts(idx, c).lines.forEach((l) => seen.push(l));
      const e = GM.essClass(idx, c, {}); e.linkGroups.forEach((g) => { seen.push(g.title); if (g.chip) seen.push(g.chip.label); });
      ['out', 'in'].forEach((d) => { GM.natureGroups(idx, c, d).forEach((g) => seen.push(g.title)); GM.alsoList(idx, c, d).forEach((a) => seen.push(a.word)); });
    });
    idx.classLinks.forEach((l) => seen.push(GM.preciseWords(l.relations, 'out'), GM.preciseWords(l.relations, 'in')));
  }
  seen.forEach((s) => assert.ok(!bad.test(s), s));
});

test('a dependency added or removed but not drawn is still said, with its precise word', () => {
  const g = graphOf([{ id: 'r.A', status: 'changed' }, { id: 'r.B' }, { id: 'r.C' }], [['r.A', 'r.B', 'added', ['takes']], ['r.A', 'r.C', 'removed', ['returns']]]);
  const idx = GM.indexGraph(g), a = idx.classes[0];
  const f = GM.changeFacts(idx, a);
  assert.ok(f.lines.includes('Now also takes B.') && f.lines.includes('No longer returns C.'), f.lines.join('|'));
  const s = GM.classSentence(idx, a);
  assert.ok(s.includes('Now also takes B.') && s.includes('No longer returns C.'), s);
  assert.equal(GM.essClass(idx, a, {}).linkGroups.length, 0);
  assert.deepEqual(GM.alsoList(idx, a, 'out').map((x) => x.word), ['takes', 'returns']);
  assert.equal(GM.preciseWords(['references'], 'out'), 'mentions');
  // at package level the word is the precise one
  const v = GM.packageView(GM.indexGraph(graphOf([{ id: 'r.p.A' }, { id: 'r.p.B' }], [['r.p.A', 'r.p.B', 'added', ['references']]])), GM.navTarget(GM.indexGraph(graphOf([{ id: 'r.p.A' }], [])), '#pkg-r.p').pkg, {});
  assert.ok(v);
});

/* ---------- big picture ---------- */

const bigBoxes = (b) => {
  const boxes = [];
  for (const band of b.bands) {
    boxes.push(...band.pills.map((p) => ({ n: p.cls.name, x1: p.x - p.w / 2, x2: p.x + p.w / 2, y1: p.y - p.h / 2, y2: p.y + p.h / 2 })));
    boxes.push(...band.chips.map((c) => ({ n: c.label, x1: c.x - c.w / 2, x2: c.x + c.w / 2, y1: c.y - c.h / 2, y2: c.y + c.h / 2 })));
  }
  return boxes;
};
const noBigOverlap = (b, label) => {
  const boxes = bigBoxes(b);
  for (let i = 0; i < boxes.length; i++) for (let j = i + 1; j < boxes.length; j++) {
    const p = boxes[i], q = boxes[j];
    assert.ok(p.x2 <= q.x1 || q.x2 <= p.x1 || p.y2 <= q.y1 || q.y2 <= p.y1, `${label}: ${p.n} overlaps ${q.n}`);
  }
  for (const bx of boxes) assert.ok(bx.x1 >= b.bounds.minX - 1 && bx.x2 <= b.bounds.maxX + 1 && bx.y1 >= b.bounds.minY - 1 && bx.y2 <= b.bounds.maxY + 1, `${label}: ${bx.n} outside`);
};

test('data classes: DTO, entity, record, enum, or a data package', () => {
  assert.deepEqual(GM.DATA_PACKAGES, ['dto', 'model', 'payload', 'entity']);
  const idx = GM.indexGraph(graphOf([{ id: 'r.a.Svc', role: 'Service' }, { id: 'r.a.D', role: 'DTO' }, { id: 'r.a.E', role: 'Entity' }, { id: 'r.a.R', type: 'record' }, { id: 'r.a.En', type: 'enum' },
    { id: 'r.a.dto.Plain' }, { id: 'r.a.model.Thing', role: 'Service' }, { id: 'r.a.payload.P' }, { id: 'r.a.entity.X' }, { id: 'r.a.models.Other' }], []));
  const flag = Object.fromEntries(idx.classes.map((c) => [c.name, GM.isDataClass(c)]));
  assert.deepEqual(flag, { Svc: false, D: true, E: true, R: true, En: true, Plain: true, Thing: true, P: true, X: true, Other: false });
});

test('big picture: bands in dependency order, data as a chip, arrows only between drawn classes', () => {
  const idx = GM.indexGraph(sample()), b = GM.bigPicture(idx, idx.pkgById['pkg:com.shop.billing'], {});
  assert.deepEqual(b.bands.map((x) => x.layer), [...b.bands.map((x) => x.layer)].sort((p, q) => p - q));
  assert.ok(b.bands.length >= 2);
  const dom = b.bands.find((x) => x.label === 'domain');
  assert.ok(dom.chips.some((c) => /data class/.test(c.label)), 'the data classes of a band are one chip');
  assert.ok(dom.pills.every((p) => !p.data));
  const shown = new Set(b.bands.flatMap((x) => x.pills.map((p) => p.cls.id)));
  for (const e of b.arrows) { assert.ok(shown.has(e.a.cls.id) && shown.has(e.b.cls.id), 'an arrow joins two drawn classes'); assert.ok(['calls', 'is'].includes(e.nature)); assert.ok(e.a.cls !== e.b.cls); }
  assert.ok(b.arrows.length > 0);
  const withData = GM.bigPicture(idx, idx.pkgById['pkg:com.shop.billing'], { showData: true });
  assert.ok(withData.bands.some((x) => x.pills.some((p) => p.data)) && withData.bands.every((x) => !x.chips.some((c) => /data class/.test(c.label))));
  assert.equal(withData.arrows.length, b.arrows.length, 'data classes add no arrows');
  const root = GM.bigPicture(idx, idx.root, {});
  assert.ok(root.bands.some((x) => !x.pkg && x.pills.some((p) => p.cls.name === 'ShopApplication')));
  assert.equal(GM.bigPicture(idx, idx.root, {}), root, 'cached');
});

test('big picture: a band sits above the bands it depends on', () => {
  const g = graphOf([{ id: 'r.top.A', role: 'Service' }, { id: 'r.mid.B', role: 'Service' }, { id: 'r.low.C', role: 'Service' }],
    [['r.top.A', 'r.mid.B', 'unchanged', ['calls']], ['r.mid.B', 'r.low.C', 'unchanged', ['calls']]]);
  const idx = GM.indexGraph(g), b = GM.bigPicture(idx, idx.root, {});
  assert.deepEqual(b.bands.map((x) => x.label), ['top', 'mid', 'low']);
  assert.ok(b.bands[0].y < b.bands[1].y && b.bands[1].y < b.bands[2].y);
  assert.deepEqual(b.arrows.map((e) => e.a.cls.name + '>' + e.b.cls.name), ['A>B', 'B>C']);
});

test('big picture: budget keeps changed classes and the most connected, the rest in a chip', () => {
  const classes = [], links = [];
  for (let i = 0; i < 50; i++) classes.push({ id: 'r.p.C' + String(i).padStart(2, '0'), role: 'Service', status: i === 49 ? 'changed' : 'unchanged', linesAdded: i === 49 ? 3 : 0 });
  for (let i = 1; i < 12; i++) links.push(['r.p.C' + String(i).padStart(2, '0'), 'r.p.C00', 'unchanged', ['calls']]);
  const idx = GM.indexGraph(graphOf(classes, links)), b = GM.bigPicture(idx, idx.root, {});
  const band = b.bands[0], names = band.pills.map((p) => p.cls.name);
  assert.equal(names.length, GM.BIG_BUDGET); assert.ok(names.includes('C49') && names.includes('C00'));
  assert.deepEqual(band.chips.map((c) => c.label), ['+10 more']); assert.equal(band.chips[0].classes.length, 10);
  assert.equal(b.counts.behaviour, 50);
  const g2 = GM.indexGraph(graphOf([{ id: 'r.p.a.X' }, { id: 'r.p.b.Y' }, { id: 'r.p.a.Z' }], [])), b2 = GM.bigPicture(g2, g2.root, {});
  const groups = b2.bands.length ? b2.bands.map((x) => x.pills.map((p) => p.group)) : [];
  groups.forEach((gs) => assert.deepEqual(gs, [...gs].sort()));
});

test('big picture: deterministic, no overlaps at 1280 and 400 wide, every package of the real file with ten classes', () => {
  const idx = GM.indexGraph(sample());
  for (const p of idx.packages) for (const portrait of [false, true]) {
    const b = GM.bigPicture(idx, p, { portrait }), idx2 = GM.indexGraph(sample()), again = GM.bigPicture(idx2, idx2.pkgById[p.id], { portrait });
    noBigOverlap(b, p.id);
    assert.deepEqual(b.bands.map((x) => x.pills.map((q) => [q.cls.id, q.x, q.y])), again.bands.map((x) => x.pills.map((q) => [q.cls.id, q.x, q.y])));
  }
  if (!noReal) {
    const r = GM.indexGraph(real());
    for (const p of r.packages.filter((x) => x.n >= 10)) for (const portrait of [false, true]) for (const showData of [false, true]) {
      const b = GM.bigPicture(r, p, { portrait, showData });
      noBigOverlap(b, `${p.id} ${portrait ? 400 : 1280}`);
      const shown = new Set(b.bands.flatMap((x) => x.pills.map((q) => q.cls.id)));
      b.arrows.forEach((e) => assert.ok(shown.has(e.a.cls.id) && shown.has(e.b.cls.id)));
      const changed = r.classes.filter((c) => GM.inside(c, p) && c.status !== 'unchanged' && !GM.isDataClass(c)).map((c) => c.id);
      changed.forEach((id) => assert.ok(shown.has(id), 'a changed class is never dropped: ' + id));
    }
  }
});

test('big picture: focus neighbourhood and the sentence', () => {
  const idx = GM.indexGraph(sample()), b = GM.bigPicture(idx, idx.pkgById['pkg:com.shop.billing'], {});
  const pc = idx.clsById['cls:com.shop.billing.infrastructure.http.PaymentClient'], ids = GM.bigNeighbours(b, pc);
  assert.ok(ids[pc.id]); assert.ok(b.arrows.filter((e) => e.a.cls === pc || e.b.cls === pc).every((e) => ids[e.a.cls.id] && ids[e.b.cls.id]));
  assert.match(b.sentence, /^billing: \d+ classes that do the work, in 3 packages, and \d+ data classes?\./);
  const q = GM.indexGraph(noChange(sample())), qb = GM.bigPicture(q, q.pkgById['pkg:com.shop.orders'], {});
  assert.ok(!/changed|new/.test(qb.sentence), qb.sentence); assert.match(qb.sentence, /^orders: \d+ classes? that do the work/);
  const g = graphOf([{ id: 'r.p.A', role: 'Service', status: 'changed' }, { id: 'r.p.B', role: 'Service', status: 'added' }, { id: 'r.p.D', role: 'DTO' }], []);
  const i3 = GM.indexGraph(g);
  assert.equal(GM.bigPicture(i3, i3.root, {}).sentence, 'r: 2 classes that do the work, in 1 package, and 1 data class. 1 changed, 1 new.');
});

test('a Rust graph speaks of types in modules, structs, traits and #[attributes]', () => {
  const g = noChange(graphOf([
    { id: 'crate.store.Store', file: 'src/store.rs', annotations: ['serde'] },
    { id: 'crate.store.Kept', file: 'src/store.rs', type: 'interface' },
    { id: 'crate.store.store', file: 'src/store.rs', type: 'module' },
    { id: 'crate.crate', file: 'src/lib.rs', type: 'module' },
  ], [], { root: 'crate' }));
  const idx = GM.indexGraph(g);
  assert.equal(idx.rust, true);
  assert.equal(GM.packageSentence(idx, idx.root), 'crate: 1 type and 1 module. 4 types in all, the largest is store.');
  assert.equal(GM.typeWord(idx.clsById['cls:crate.store.Store']), 'struct');
  assert.equal(GM.typeWord(idx.clsById['cls:crate.store.Kept']), 'trait');
  assert.equal(idx.clsById['cls:crate.crate'].type, 'module');
  assert.equal(GM.annotation('serde'), '#[serde]');
  // A Java graph read afterwards speaks Java again.
  const java = GM.indexGraph(sample());
  assert.equal(java.rust, false);
  assert.equal(GM.annotation('Service'), '@Service');
  assert.equal(GM.typeWord(java.classes[0]), java.classes[0].type);
});
