// Builds the zoomable service map: node mockups/build-zoom.mjs [graph file] [repo] [rev]
// Positions come from a layered graph layout (ELK), worked out here so the page only draws.
// Each module is laid out on its own, then the modules are laid out against each other.
import fs from 'node:fs'; import path from 'node:path'; import { fileURLToPath } from 'node:url'; import { execFileSync } from 'node:child_process';
import ELK from 'elkjs';
const here = path.dirname(fileURLToPath(import.meta.url));
const src = process.argv[2] || path.join(here, '..', 'viewer', 'data', 'btlr-marked.json');
const repo = process.argv[3] || 'C:/Users/Benjamin/Documents/git/btlr', rev = process.argv[4] || 'trial/architecture-marks';
const g = JSON.parse(fs.readFileSync(src, 'utf8'));
const elk = new ELK();

const MARKS = 'architecture';
const TIER = { 'Entry point': 0, 'Use case': 0, 'Rule': 0, 'Port': 0, 'Domain object': 0, 'Adapter': 1 };
const LAYER = { 'Entry point': 0, 'Use case': 1, 'Rule': 1, 'Port': 2, 'Domain object': 3 };
const BOX = [{ w: 250, h: 124 }, { w: 230, h: 84 }, { w: 190, h: 40 }];   // skeleton, support, carrier
const HEAD = 64, PAD = 24, GHEAD = 34, GGAP = 8;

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

// Why one class needs another, in a few words, from the relation and the methods it calls.
function why(l) {
  const to = by[l.to], calls = (l.calls || []).filter(c => c.status !== 'removed');
  if (calls.length) {
    const names = calls.slice(0, 3).map(c => c.method + '()').join(', ') + (calls.length > 3 ? ' and ' + (calls.length - 3) + ' more' : '');
    const doc = calls.map(c => (to.methods.find(m => m.name === c.method && m.summary) || {}).summary).find(Boolean);
    return { verb: 'calls ' + names, doc: doc || '' };
  }
  const r = l.relations, verb = r.includes('implements') ? 'implements it' : r.includes('extends') ? 'extends it' : r.includes('holds') ? 'keeps one' : r.includes('creates') ? 'creates it'
    : r.includes('takes') || r.includes('returns') ? 'receives or returns it' : r.includes('throws') ? 'throws it' : 'mentions it';
  return { verb, doc: '' };
}

// ---- modules and their declared dependencies ---------------------------------------------
const mods = g.nodes.filter(n => n.kind === 'package' && n.parent === root.id && n.name !== MARKS).map(p => {
  let uses = [];
  try {
    const text = execFileSync('git', ['-C', repo, 'show', rev + ':backend/src/main/java/' + root.name.replace(/\./g, '/') + '/' + p.name + '/package-info.java'], { encoding: 'utf8' });
    const m = text.match(/@AppModule(?:\(\s*uses\s*=\s*\{([^}]*)\}\s*\))?/); if (m) uses = (m[1] || '').split(',').map(s => s.trim().replace(/"/g, '')).filter(Boolean);
  } catch (e) { /* no descriptor */ }
  return { n: p.name, purpose: p.summary, uses, mine: classes.filter(c => mod(c.id) === p.name) };
});
const modBy = {}; mods.forEach(m => { modBy[m.n] = m; });
const reach = (a, b, skipDirect) => modBy[a].uses.some(u => (u === b && !skipDirect) || (u !== b && reach(u, b)));
const actual = {};
links.forEach(l => { const a = mod(l.from), b = mod(l.to); if (a !== b) (actual[a + '>' + b] ||= []).push(l); });
const behind = (a, b) => (actual[a + '>' + b] || []).slice().sort((x, y) => works(y) - works(x) || tier(by[x.to]) - tier(by[y.to])).map(l => ({ a: l.from, b: l.to, ...why(l) }));
const modEdges = [];
mods.forEach(m => m.uses.forEach(u => { if (!reach(m.n, u, true)) modEdges.push({ a: m.n, b: u, k: 'declared' }); }));
Object.keys(actual).forEach(k => { const [a, b] = k.split('>'); if (!modBy[a].uses.includes(b)) modEdges.push({ a, b, k: 'violation' }); });

const LAYOUT = { 'elk.algorithm': 'layered', 'elk.separateConnectedComponents': 'false', 'elk.direction': 'DOWN', 'elk.edgeRouting': 'ORTHOGONAL', 'elk.layered.nodePlacement.strategy': 'NETWORK_SIMPLEX', 'elk.layered.crossingMinimization.semiInteractive': 'false' };
const points = e => { const s = e.sections[0]; return [s.startPoint].concat(s.bendPoints || [], [s.endPoint]).map(p => [Math.round(p.x), Math.round(p.y)]); };

// ---- inside each module -------------------------------------------------------------------
const nodes = {};
for (const m of mods) {
  const of = t => m.mine.filter(c => tier(c) === t), skeleton = of(0), ids = new Set(skeleton.map(c => c.id));
  const children = skeleton.map(c => ({ id: c.id, width: BOX[0].w, height: BOX[0].h, layoutOptions: { 'elk.partitioning.partition': String(key(c) ? 1 : LAYER[c.role]) } }));
  const groups = [1, 2].map(t => {
    const items = of(t).sort((x, y) => t === 1 ? y.lines - x.lines : x.role.localeCompare(y.role) || x.name.localeCompare(y.name)); if (!items.length) return null;
    const cols = Math.min(items.length, t === 1 ? 3 : 4), rows = Math.ceil(items.length / cols);
    return { t, items, cols, id: 'grp:' + m.n + ':' + t, w: cols * BOX[t].w + (cols + 1) * GGAP, h: GHEAD + rows * (BOX[t].h + GGAP) + GGAP };
  }).filter(Boolean);
  groups.forEach(gr => children.push({ id: gr.id, width: gr.w, height: gr.h, layoutOptions: { 'elk.partitioning.partition': String(3 + gr.t) } }));
  const inner = links.filter(l => ids.has(l.from) && ids.has(l.to) && works(l) && by[l.to].role !== 'Domain object');
  const out = await elk.layout({
    id: m.n, children, edges: inner.map((l, i) => ({ id: 'e' + i, sources: [l.from], targets: [l.to] })),
    layoutOptions: { ...LAYOUT, 'elk.partitioning.activate': 'true', 'elk.spacing.nodeNode': '26', 'elk.layered.spacing.nodeNodeBetweenLayers': '46', 'elk.spacing.edgeNode': '18', 'elk.padding': '[top=' + (HEAD + PAD) + ',left=' + PAD + ',bottom=' + PAD + ',right=' + PAD + ']' },
  });
  m.w = Math.round(out.width); m.h = Math.round(out.height); m.sizes = [skeleton.length, of(1).length, of(2).length];
  const at = {}; out.children.forEach(c => { at[c.id] = c; });
  m.local = { at, edges: (out.edges || []).map((e, i) => ({ a: inner[i].from, b: inner[i].to, pts: points(e) })), groups };
}

// ---- the modules against each other ------------------------------------------------------
const top = await elk.layout({
  id: 'root', children: mods.map(m => ({ id: m.n, width: m.w, height: m.h })),
  edges: modEdges.map((e, i) => ({ id: 'm' + i, sources: [e.a], targets: [e.b], layoutOptions: { 'elk.layered.priority.direction': e.k === 'declared' ? '10' : '0' } })),
  layoutOptions: { ...LAYOUT, 'elk.spacing.nodeNode': '110', 'elk.layered.spacing.nodeNodeBetweenLayers': '150', 'elk.spacing.edgeNode': '50', 'elk.spacing.edgeEdge': '30', 'elk.layered.spacing.edgeEdgeBetweenLayers': '30', 'elk.layered.spacing.edgeNodeBetweenLayers': '50', 'elk.padding': '[top=40,left=40,bottom=40,right=40]' },
});
top.children.forEach(c => { modBy[c.id].x = Math.round(c.x); modBy[c.id].y = Math.round(c.y); });
top.edges.forEach((e, i) => { modEdges[i].pts = points(e); modEdges[i].links = behind(modEdges[i].a, modEdges[i].b); });

const uses = {};
links.forEach(l => { (uses[l.from] ||= []).push({ to: l.to, ...why(l), w: works(l) ? 1 : 0 }); });
const out = mods.map(m => {
  const L = m.local, shift = p => [p[0] + m.x, p[1] + m.y];
  const place = (c, x, y, t) => { nodes[c.id] = { n: c.name, r: c.role + (key(c) ? ', key' : ''), t, d: c.summary, l: c.lines, m: m.n, x: Math.round(x), y: Math.round(y), w: BOX[t].w, h: BOX[t].h, u: (uses[c.id] || []).sort((a, b) => b.w - a.w || nodeTier(a.to) - nodeTier(b.to)).map(u => ({ to: u.to, verb: u.verb, doc: u.doc })) }; };
  m.mine.filter(c => tier(c) === 0).forEach(c => place(c, m.x + L.at[c.id].x, m.y + L.at[c.id].y, 0));
  const groups = L.groups.map(gr => {
    const o = L.at[gr.id], gx = m.x + o.x, gy = m.y + o.y;
    gr.items.forEach((c, i) => place(c, gx + GGAP + (i % gr.cols) * (BOX[gr.t].w + GGAP), gy + GHEAD + Math.floor(i / gr.cols) * (BOX[gr.t].h + GGAP), gr.t));
    return { t: gr.t, x: Math.round(gx), y: Math.round(gy), w: gr.w, h: gr.h, n: gr.items.length };
  });
  return { n: m.n, purpose: m.purpose, uses: m.uses, x: m.x, y: m.y, w: m.w, h: m.h, sizes: m.sizes, groups, edges: L.edges.map(e => ({ a: e.a, b: e.b, pts: e.pts.map(shift) })) };
});
function nodeTier(id) { return tier(by[id]); }

const data = { repo: g.repo, rev, w: Math.round(top.width), h: Math.round(top.height), head: HEAD, modules: out, modEdges, nodes };
const page = fs.readFileSync(path.join(here, 'zoom.template.html'), 'utf8').replace('/*DATA*/null', () => JSON.stringify(data).replace(/</g, '\\u003c'));
fs.writeFileSync(path.join(here, 'zoom-map.html'), page);
console.log('world', data.w, 'x', data.h, '|', out.map(m => m.n + ' ' + m.w + 'x' + m.h + ' @' + m.x + ',' + m.y).join(' | '));
console.log(modEdges.map(e => e.a + '>' + e.b + ' ' + e.k + ' ' + e.pts.length + 'pts ' + e.links.length + ' links').join('\n'));
console.log('page', Math.round(fs.statSync(path.join(here, 'zoom-map.html')).size / 1024) + ' KB');
