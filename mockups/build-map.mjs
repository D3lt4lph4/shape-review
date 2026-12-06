// Builds the service map from architecture marks: node mockups/build-map.mjs [graph file] [repo] [rev]
// The graph file gives classes, roles and links. The module descriptors (purpose and allowed
// dependencies) are read from each module's package-info.java at the same revision.
import fs from 'node:fs'; import path from 'node:path'; import { fileURLToPath } from 'node:url'; import { execFileSync } from 'node:child_process';
const here = path.dirname(fileURLToPath(import.meta.url));
const src = process.argv[2] || path.join(here, '..', 'viewer', 'data', 'btlr-marked.json');
const repo = process.argv[3] || 'C:/Users/Benjamin/Documents/git/btlr', rev = process.argv[4] || 'trial/architecture-marks';
const g = JSON.parse(fs.readFileSync(src, 'utf8'));

const MARKS = 'architecture';
const TIER = { 'Entry point': 0, 'Use case': 0, 'Rule': 0, 'Port': 0, 'Domain object': 0, 'Adapter': 1 };
const LAYER = { 'Entry point': 0, 'Use case': 1, 'Rule': 1, 'Port': 2, 'Domain object': 3 };
const LIMIT = 300;

const by = {}; g.nodes.forEach(n => { by[n.id] = n; });
const root = g.nodes.find(n => n.kind === 'package' && !n.parent);
const topOf = id => { let n = by[id]; while (n.parent && n.parent !== root.id) n = by[n.parent]; return n; };
const mod = id => topOf(id).name;
const classes = g.nodes.filter(n => n.kind === 'class' && n.parent !== root.id && mod(n.id) !== MARKS);
const inMap = new Set(classes.map(c => c.id));
const key = c => c.annotations.includes('Key');
const tier = c => key(c) ? 0 : (TIER[c.role] ?? 2);
const links = g.links.filter(l => l.kind === 'depends' && inMap.has(l.from) && inMap.has(l.to) && l.from !== l.to && l.relations.some(r => r !== 'annotated'));
const works = l => ['calls', 'holds', 'implements', 'extends'].some(r => l.relations.includes(r));
const list = a => a.length < 2 ? a.join('') : a.slice(0, -1).join(', ') + ' and ' + a[a.length - 1];
const plural = (n, one, many) => n + ' ' + (n === 1 ? one : many || one + 's');

// ---- modules and their declared dependencies ---------------------------------------------
const mods = g.nodes.filter(n => n.kind === 'package' && n.parent === root.id && n.name !== MARKS).map(p => {
  let uses = [], declared = false;
  try {
    const text = execFileSync('git', ['-C', repo, 'show', rev + ':backend/src/main/java/' + root.name.replace(/\./g, '/') + '/' + p.name + '/package-info.java'], { encoding: 'utf8' });
    const m = text.match(/@AppModule(?:\(\s*uses\s*=\s*\{([^}]*)\}\s*\))?/); if (m) { declared = true; uses = (m[1] || '').split(',').map(s => s.trim().replace(/"/g, '')).filter(Boolean); }
  } catch (e) { /* no descriptor */ }
  return { n: p.name, purpose: p.summary, uses, declared, mine: classes.filter(c => mod(c.id) === p.name) };
});
const modBy = {}; mods.forEach(m => { modBy[m.n] = m; });
const depth = m => m.uses.length ? 1 + Math.max(...m.uses.map(u => depth(modBy[u]))) : 0;
mods.forEach(m => { m.depth = depth(m); });
mods.sort((a, b) => b.depth - a.depth || b.mine.length - a.mine.length);
const reach = (a, b, skipDirect) => modBy[a].uses.some(u => (u === b && !skipDirect) || (u !== b && reach(u, b)));

const actual = {};
links.forEach(l => { const a = mod(l.from), b = mod(l.to); if (a !== b) (actual[a + '>' + b] ||= []).push(l); });
const modEdges = [];
mods.forEach(m => m.uses.forEach(u => { if (!reach(m.n, u, true)) modEdges.push({ a: m.n, b: u, k: 'declared' }); }));
const violations = Object.entries(actual).filter(([k]) => { const [a, b] = k.split('>'); return !modBy[a].uses.includes(b); })
  .map(([k, ls]) => { const [a, b] = k.split('>'); return { a, b, ls }; });
violations.forEach(v => modEdges.push({ a: v.a, b: v.b, k: 'violation' }));

// ---- classes ----------------------------------------------------------------------------
const nodes = {};
const operations = c => c.methods.filter(m => m.visibility === 'public' && !m.constructor && m.kind !== 'accessor');
mods.forEach(m => {
  const ids = new Set(m.mine.map(c => c.id)), of = t => m.mine.filter(c => tier(c) === t);
  const rows = [], put = (t, cs) => { for (let i = 0; i < cs.length; i += 3) rows.push({ t, ids: cs.slice(i, i + 3).map(c => c.id) }); };
  const layers = [[], [], [], []];
  of(0).forEach(c => layers[key(c) ? 1 : LAYER[c.role]].push(c));
  layers.forEach(l => l.sort((x, y) => y.lines - x.lines));
  // Top to bottom: entry points, use cases and rules, ports, the support behind them, domain objects, carriers.
  put(0, layers[0]); put(0, layers[1]); put(0, layers[2]);
  put(1, of(1).sort((x, y) => y.lines - x.lines));
  put(0, layers[3]);
  put(2, of(2).sort((x, y) => x.role.localeCompare(y.role) || x.name.localeCompare(y.name)));
  m.rows = rows;
  const inside = links.filter(l => ids.has(l.from) && ids.has(l.to));
  m.links = inside.map(l => [l.from, l.to]);
  m.edges = inside.filter(l => works(l) && tier(by[l.from]) < 2 && tier(by[l.to]) < 2 && by[l.to].role !== 'Domain object').map(l => ({ a: l.from, b: l.to }));
  m.mine.forEach(c => {
    const out = links.filter(l => l.from === c.id && mod(l.to) !== m.n && works(l) && tier(by[l.to]) < 2).map(l => mod(l.to) + '.' + by[l.to].name);
    nodes[c.id] = { n: c.name, r: c.role + (key(c) ? ', key' : ''), t: tier(c), d: c.summary, l: c.lines, o: out };
  });
  m.sizes = [of(0).length, of(1).length, of(2).length];
});

// ---- where the code does not follow the norms yet ----------------------------------------
const norms = [];
norms.push({
  title: plural(violations.length, 'dependency between modules is', 'dependencies between modules are') + ' not declared',
  text: 'A module may only use the modules its descriptor names. These links go against that.',
  rows: violations.map(v => { const w = v.ls.filter(works), l = (w.length ? w : v.ls)[0]; return { code: v.a + ' → ' + v.b, note: by[l.from].name + ' uses ' + by[l.to].name + (v.ls.length > 1 ? ', and ' + plural(v.ls.length - 1, 'more link') : '') }; }),
});
{
  const cross = links.filter(l => mod(l.from) !== mod(l.to)), inner = cross.filter(l => tier(by[l.to]) > 0), hit = {};
  inner.forEach(l => { hit[l.to] = (hit[l.to] || 0) + 1; });
  norms.push({
    title: inner.length + ' of ' + cross.length + ' links between modules reach past the skeleton',
    text: 'Other modules should only touch a module\'s skeleton classes. These support and carrier classes are used from outside the most.',
    rows: Object.entries(hit).sort((a, b) => b[1] - a[1]).slice(0, 6).map(([id, n]) => ({ code: mod(id) + '.' + by[id].name, note: by[id].role + ', used from outside by ' + plural(n, 'class', 'classes') })),
  });
}
{
  const big = classes.filter(c => c.lines > LIMIT).sort((a, b) => b.lines - a.lines);
  norms.push({ title: plural(big.length, 'class is', 'classes are') + ' over ' + LIMIT + ' lines', text: 'One class should hold one idea.', rows: big.map(c => ({ code: c.name, note: c.lines.toLocaleString('en-US') + ' lines, ' + c.role.toLowerCase() })) });
}
{
  const many = classes.filter(c => c.role === 'Use case' && operations(c).length > 5).sort((a, b) => operations(b).length - operations(a).length);
  norms.push({ title: plural(many.length, 'use-case class holds', 'use-case classes hold') + ' more than five operations', text: 'One use case per class makes each exchange a class you can point at.', rows: many.map(c => ({ code: c.name, note: operations(c).length + ' public operations' })) });
}
{
  const skeleton = classes.filter(c => tier(c) === 0), all = skeleton.flatMap(c => operations(c).map(m => [c, m])), bare = all.filter(([, m]) => !m.summary), per = {};
  bare.forEach(([c]) => { per[c.name] = (per[c.name] || 0) + 1; });
  const rows = Object.entries(per).sort((a, b) => b[1] - a[1]).map(([n, k]) => ({ code: n, note: plural(k, 'public method') + ' without a sentence' }));
  classes.filter(c => c.role === 'Entry point').forEach(c => { const hidden = c.methods.filter(m => m.visibility === 'private' && /Tool$/.test(m.name)); if (hidden.length) rows.push({ code: c.name, note: plural(hidden.length, 'tool') + ' declared as private methods of one class, ' + hidden.filter(m => m.summary).length + ' with a sentence' }); });
  norms.push({ title: (all.length - bare.length) + ' of ' + all.length + ' skeleton operations carry a sentence', text: 'The sentence is what labels an arrow on a diagram.', rows });
}
{
  const none = classes.filter(c => !c.role);
  norms.push({ title: none.length ? plural(none.length, 'class has', 'classes have') + ' no role' : 'Every class has a role', text: 'Stated by an architecture mark on ' + classes.filter(c => c.role in TIER || c.role === 'Carrier').length + ' classes, and read from an existing Spring or JPA annotation or the class name on the other ' + classes.filter(c => !(c.role in TIER) && c.role !== 'Carrier').length + '.', rows: none.map(c => ({ code: c.name, note: mod(c.id) })) });
}

const total = t => classes.filter(c => tier(c) === t).length;
const data = {
  repo: g.repo, rev, sizes: [total(0), total(1), total(2)], nodes, norms, modEdges,
  modules: mods.map(m => ({ n: m.n, purpose: m.purpose, uses: m.uses, depth: m.depth, rows: m.rows, edges: m.edges, links: m.links, sizes: m.sizes })),
};
const page = fs.readFileSync(path.join(here, 'map.template.html'), 'utf8').replace('/*DATA*/null', () => JSON.stringify(data).replace(/</g, '\\u003c'));
fs.writeFileSync(path.join(here, 'service-map.html'), page);
console.log(data.sizes, mods.map(m => m.n + ' d' + m.depth + ' ' + m.sizes).join(' | '));
norms.forEach(n => console.log('-', n.title, '\n    ' + n.rows.map(r => r.code + ': ' + r.note).join('\n    ')));
