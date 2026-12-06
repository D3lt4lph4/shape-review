// Builds the zoomable map where support and carrier classes sit where they are used:
//   node mockups/build-placed.mjs [graph file] [repo] [rev]
// A class that is not part of the skeleton becomes
//   - a satellite box beside the one skeleton class that uses it (inputs left, outputs right),
//   - a satellite of the port it implements or sits behind,
//   - a box of its own between the two to four skeleton classes that use it, with a line to each,
//   - a member of the module's shared types (five users or more), or of its wiring box (none).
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
const MW = 280, MH = 124;                            // a skeleton box
const SW = 200, SH = 30, SGAP = 5, GLABEL = 17, RAIL = 22;   // a satellite, the label over a group of them, the gap that holds the connecting rail
const FW = 210, FH = 34;                             // a class that sits between several users
const GW = 200, GH = 36, GHEAD = 34, GGAP = 8;      // boxes inside a shared-types or wiring group
const HEAD = 64, PAD = 24, SHARED_FROM = 5;
const SIDE = { in: 'L', uses: 'L', out: 'R', throws: 'R', behind: 'R' }, ORDER = ['in', 'uses', 'out', 'throws', 'behind'];
const LABEL = { in: 'takes', out: 'returns', throws: 'throws', uses: 'uses', behind: 'behind it' };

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
const linkOf = {}; links.forEach(l => { linkOf[l.from + '>' + l.to] = l; });
const usersOf = {}; links.forEach(l => { (usersOf[l.to] ||= []).push(l.from); });
const names = ms => [...new Set(ms.map(m => m.name + '()'))].slice(0, 3).join(', ') + (new Set(ms.map(m => m.name)).size > 3 ? ' and more' : '');

// Why one class needs another, in a few words, from the relation and the methods it calls.
function why(l) {
  const to = by[l.to], calls = (l.calls || []).filter(c => c.status !== 'removed');
  if (calls.length) {
    const called = calls.slice(0, 3).map(c => c.method + '()').join(', ') + (calls.length > 3 ? ' and ' + (calls.length - 3) + ' more' : '');
    return { verb: 'calls ' + called, doc: calls.map(c => (to.methods.find(m => m.name === c.method && m.summary) || {}).summary).find(Boolean) || '' };
  }
  const r = l.relations, verb = r.includes('implements') ? 'implements it' : r.includes('extends') ? 'extends it' : r.includes('holds') ? 'keeps one' : r.includes('creates') ? 'creates it'
    : r.includes('takes') || r.includes('returns') ? 'receives or returns it' : r.includes('throws') ? 'throws it' : 'mentions it';
  return { verb, doc: '' };
}

// How class `u` uses the data or support class `c`: as a parameter, a return value, a field...
function usage(u, c) {
  const re = new RegExp('(^|[^A-Za-z0-9_])' + c.name + '([^A-Za-z0-9_]|$)'), l = linkOf[u.id + '>' + c.id], r = l ? l.relations : [];
  const ins = [], outs = [];
  u.methods.forEach(m => { const cut = m.signature.lastIndexOf('): '), params = cut < 0 ? m.signature : m.signature.slice(0, cut + 1), ret = cut < 0 ? '' : m.signature.slice(cut + 2); if (re.test(params.slice(params.indexOf('(')))) ins.push(m); if (re.test(ret)) outs.push(m); });
  const field = u.fields.find(f => re.test(f.type)), parts = [];
  if (ins.length) parts.push('parameter of ' + names(ins));
  if (outs.length) parts.push('returned by ' + names(outs));
  if (!parts.length) parts.push(r.includes('implements') ? 'implements it' : r.includes('extends') ? 'extends it' : r.includes('calls') ? why(l).verb : field ? 'kept in the field ' + field.name : r.includes('creates') ? 'created here' : r.includes('throws') ? 'thrown here' : 'mentioned in the code');
  const kind = c.role === 'Exception' ? 'throws' : ins.some(m => !m.constructor) ? 'in' : outs.length ? 'out' : 'uses';
  return { how: parts.join('; '), kind };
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
const behindArrow = (a, b) => (actual[a + '>' + b] || []).slice().sort((x, y) => works(y) - works(x) || tier(by[x.to]) - tier(by[y.to])).map(l => ({ a: l.from, b: l.to, ...why(l) }));
const modEdges = [];
mods.forEach(m => m.uses.forEach(u => { if (!reach(m.n, u, true)) modEdges.push({ a: m.n, b: u, k: 'declared' }); }));
Object.keys(actual).forEach(k => { const [a, b] = k.split('>'); if (!modBy[a].uses.includes(b)) modEdges.push({ a, b, k: 'violation' }); });

// ---- where each support and carrier class belongs ---------------------------------------
// place[id] = { kind: 'sat', host, slot } | { kind: 'free', hosts: [ids] } | { kind: 'shared' } | { kind: 'wiring' }
const place = {};
const hostsOf = p => p.kind === 'sat' ? [[p.host, p.slot === 'behind' ? 'behind' : p.slot]] : p.kind === 'free' ? p.hosts.map(h => [h, 'uses']) : [];
for (const m of mods) {
  const rest = m.mine.filter(c => tier(c) > 0), local = c => (usersOf[c.id] || []).filter(u => mod(u) === m.n).map(u => by[u]);
  rest.forEach(c => { const port = links.find(l => l.from === c.id && mod(l.to) === m.n && by[l.to].role === 'Port' && (l.relations.includes('implements') || l.relations.includes('extends'))); if (port) place[c.id] = { kind: 'sat', host: port.to, slot: 'behind' }; });
  for (let pass = 0, moved = true; moved && pass < 12; pass++) {
    moved = false;
    for (const c of rest) {
      if (place[c.id]) continue;
      const users = local(c), hosts = {}; let waiting = false;
      if (!users.length) { place[c.id] = { kind: (usersOf[c.id] || []).length ? 'shared' : 'wiring' }; moved = true; continue; }
      if (new Set(usersOf[c.id]).size >= SHARED_FROM) { place[c.id] = { kind: 'shared' }; moved = true; continue; }
      for (const u of users) {
        if (tier(u) === 0) { hosts[u.id] = usage(u, c).kind; continue; }
        const p = place[u.id]; if (!p) { waiting = true; break; }
        hostsOf(p).forEach(([h, k]) => { hosts[h] ||= k; });
      }
      if (waiting && pass < 10) continue;
      const ids = Object.keys(hosts);
      place[c.id] = !ids.length || ids.length >= SHARED_FROM ? { kind: 'shared' } : ids.length === 1 ? { kind: 'sat', host: ids[0], slot: hosts[ids[0]] } : { kind: 'free', hosts: ids };
      moved = true;
    }
  }
  rest.forEach(c => { place[c.id] ||= { kind: 'shared' }; });
}

const LAYOUT = { 'elk.algorithm': 'layered', 'elk.separateConnectedComponents': 'false', 'elk.direction': 'DOWN', 'elk.edgeRouting': 'ORTHOGONAL', 'elk.layered.nodePlacement.strategy': 'NETWORK_SIMPLEX' };
const points = e => { const s = e.sections[0]; return [s.startPoint].concat(s.bendPoints || [], [s.endPoint]).map(p => [Math.round(p.x), Math.round(p.y)]); };

// ---- inside each module -------------------------------------------------------------------
// A skeleton class and its satellites form one cluster: satellites in a column on each side.
function cluster(c) {
  const held = {}; Object.entries(place).forEach(([id, p]) => { if (p.kind === 'sat' && p.host === c.id) (held[p.slot] ||= []).push(id); });
  const cols = { L: [], R: [] };
  ORDER.forEach(k => { if (held[k]) cols[SIDE[k]].push({ k, ids: held[k].sort((a, b) => tier(by[a]) - tier(by[b]) || by[a].name.localeCompare(by[b].name)) }); });
  // One side empty and the other holding several groups: move its last group across, for balance.
  for (const [a, b] of [['L', 'R'], ['R', 'L']]) if (!cols[a].length && cols[b].length > 1) cols[a].push(cols[b].pop());
  const height = col => col.reduce((y, gr) => y + GLABEL + gr.ids.length * (SH + SGAP), 0);
  const left = cols.L.length ? SW + RAIL : 0, right = cols.R.length ? SW + RAIL : 0;
  return { cols, mainX: left, w: left + MW + right, h: Math.max(MH, height(cols.L), height(cols.R)), count: ORDER.filter(k => held[k]).map(k => LABEL[k] + ' ' + held[k].length).join(' · ') };
}
for (const m of mods) {
  const skeleton = m.mine.filter(c => tier(c) === 0), ids = new Set(skeleton.map(c => c.id)), part = c => key(c) ? 1 : LAYER[c.role];
  m.shape = {}; skeleton.forEach(c => { m.shape[c.id] = cluster(c); });
  const children = skeleton.map(c => { const s = m.shape[c.id], px = s.mainX + MW / 2; return { id: c.id, width: s.w, height: s.h,
    ports: [{ id: c.id + ':n', x: px, y: 0, width: 0, height: 0, layoutOptions: { 'elk.port.side': 'NORTH' } }, { id: c.id + ':s', x: px, y: s.h, width: 0, height: 0, layoutOptions: { 'elk.port.side': 'SOUTH' } }],
    layoutOptions: { 'elk.partitioning.partition': String(part(c)), 'elk.portConstraints': 'FIXED_POS' } }; });
  const free = m.mine.filter(c => tier(c) > 0 && place[c.id].kind === 'free');
  free.forEach(c => children.push({ id: c.id, width: FW, height: FH, layoutOptions: { 'elk.partitioning.partition': String(Math.max(...place[c.id].hosts.map(h => part(by[h])))) } }));
  const groups = ['shared', 'wiring'].map((kind, i) => {
    const items = m.mine.filter(c => tier(c) > 0 && place[c.id].kind === kind).sort((x, y) => x.role.localeCompare(y.role) || x.name.localeCompare(y.name)); if (!items.length) return null;
    const cols = Math.min(items.length, 4), rows = Math.ceil(items.length / cols);
    return { kind, items, cols, id: 'grp:' + m.n + ':' + kind, part: 4 + i, w: cols * GW + (cols + 1) * GGAP, h: GHEAD + rows * (GH + GGAP) + GGAP };
  }).filter(Boolean);
  groups.forEach(gr => children.push({ id: gr.id, width: gr.w, height: gr.h, layoutOptions: { 'elk.partitioning.partition': String(gr.part) } }));
  const inner = links.filter(l => ids.has(l.from) && ids.has(l.to) && works(l) && by[l.to].role !== 'Domain object').map(l => ({ a: l.from, b: l.to, k: 'call' }));
  free.forEach(c => place[c.id].hosts.forEach(h => inner.push({ a: h, b: c.id, k: 'share' })));
  const out = await elk.layout({
    id: m.n, children, edges: inner.map((e, i) => ({ id: 'e' + i, sources: [e.a + ':s'], targets: [e.k === 'call' ? e.b + ':n' : e.b] })),
    layoutOptions: { ...LAYOUT, 'elk.partitioning.activate': 'true', 'elk.spacing.nodeNode': '34', 'elk.layered.spacing.nodeNodeBetweenLayers': '56', 'elk.spacing.edgeNode': '20', 'elk.spacing.edgeEdge': '12', 'elk.padding': '[top=' + (HEAD + PAD) + ',left=' + PAD + ',bottom=' + PAD + ',right=' + PAD + ']' },
  });
  m.w = Math.round(out.width); m.h = Math.round(out.height);
  const at = {}; out.children.forEach(c => { at[c.id] = c; });
  m.local = { at, free, groups, edges: (out.edges || []).map((e, i) => ({ ...inner[i], pts: points(e) })) };
}

// ---- the modules against each other ------------------------------------------------------
// A strict top-to-bottom layering of the modules makes a tall, narrow picture. Instead the modules
// are stacked in columns, in dependency order, with the number of columns that brings the whole
// map closest to RATIO. The arrows between modules then run through the gaps between columns.
const RATIO = 1.25, GAPY = 170, MARGIN = 120, LANE = 16, CHANNEL = 110;
const depth = m => m.uses.length ? 1 + Math.max(...m.uses.map(u => depth(modBy[u]))) : 0;
const order = mods.slice().sort((x, y) => depth(y) - depth(x) || y.w * y.h - x.w * x.h);
const pack = n => { const cols = Array.from({ length: n }, () => ({ items: [], h: 0, w: 0 })); order.forEach(m => { const c = cols.reduce((x, y) => y.h < x.h ? y : x); c.items.push(m); c.h += m.h + GAPY; c.w = Math.max(c.w, m.w); }); return cols.filter(c => c.items.length); };
const shape = cols => (cols.reduce((w, c) => w + c.w, 0) + (cols.length + 1) * 2 * CHANNEL) / (Math.max(...cols.map(c => c.h)) - GAPY + 2 * MARGIN);
const cols = [2, 3, 4, 5].map(pack).sort((x, y) => Math.abs(Math.log(shape(x) / RATIO)) - Math.abs(Math.log(shape(y) / RATIO)))[0];
cols.forEach((c, i) => { let y = MARGIN; c.gaps = [MARGIN / 2]; c.items.forEach(m => { m.col = i; m.y = y; y += m.h + GAPY; c.gaps.push(y - GAPY / 2); }); });
const H = Math.max(...cols.map(c => c.gaps[c.gaps.length - 1])) + MARGIN / 2;

// Plan each arrow: which side it leaves from, which gaps between columns it runs down, and where
// it crosses a column that lies between its two ends.
const lanes = {}, lane = (k, e) => { (lanes[k] ||= []).push(e); };
const plans = modEdges.map((e, i) => {
  const A = modBy[e.a], B = modBy[e.b], a = A.col, b = B.col, plan = { e, A, B, chans: [], cross: [] };
  let y = (A.y + A.h / 2 + B.y + B.h / 2) / 2;
  if (a === b) { const left = (lanes['c' + a] || []).length < (lanes['c' + (a + 1)] || []).length; plan.from = plan.to = left ? 'L' : 'R'; plan.chans = [left ? a : a + 1]; }
  else {
    const dir = a < b ? 1 : -1; plan.from = dir > 0 ? 'R' : 'L'; plan.to = dir > 0 ? 'L' : 'R';
    for (let c = a; c !== b; c += dir) { plan.chans.push(dir > 0 ? c + 1 : c); if (c !== a) { const gaps = cols[c].gaps, g = gaps.reduce((best, gy, gi) => Math.abs(gy - y) < Math.abs(gaps[best] - y) ? gi : best, 0); plan.cross.push({ col: c, g }); lane('g' + c + ':' + g, i); } }
  }
  plan.chans.forEach(c => lane('c' + c, i)); lane('p' + e.a + plan.from, i); lane('p' + e.b + plan.to, i);
  return plan;
});
const slot = (k, i) => { const list = lanes[k]; return (list.indexOf(i) - (list.length - 1) / 2) * LANE; };
const width = c => Math.max(CHANNEL, ((lanes['c' + c] || []).length + 1) * LANE + 60);
let cursor = 0; const chanX = [];
cols.forEach((c, i) => { chanX.push(cursor + width(i) / 2); cursor += width(i); c.items.forEach(m => { m.x = Math.round(cursor + (c.w - m.w) / 2); }); cursor += c.w; });
chanX.push(cursor + width(cols.length) / 2); const WORLD_W = Math.round(cursor + width(cols.length));
plans.forEach((p, i) => {
  const port = (m, side, k) => { const list = lanes[k]; return [side === 'L' ? m.x : m.x + m.w, Math.round(m.y + m.h * (list.indexOf(i) + 1) / (list.length + 1))]; };
  const start = port(p.A, p.from, 'p' + p.e.a + p.from), end = port(p.B, p.to, 'p' + p.e.b + p.to), pts = [start];
  let y = start[1];
  p.chans.forEach((c, k) => {
    const x = Math.round(chanX[c] + slot('c' + c, i));
    pts.push([x, y]);
    if (k < p.cross.length) { const cr = p.cross[k]; y = Math.round(cols[cr.col].gaps[cr.g] + slot('g' + cr.col + ':' + cr.g, i)); pts.push([x, y]); }
  });
  pts.push([pts[pts.length - 1][0], end[1]], end);
  p.e.pts = pts.filter((q, k) => !k || q[0] !== pts[k - 1][0] || q[1] !== pts[k - 1][1]); p.e.links = behindArrow(p.e.a, p.e.b);
});

// ---- everything in map coordinates --------------------------------------------------------
const nodes = {}, rails = [], labels = [];
const uses = {};
links.forEach(l => { (uses[l.from] ||= []).push({ to: l.to, ...why(l), w: works(l) ? 1 : 0 }); });
const describe = (c, t) => ({ n: c.name, r: c.role + (key(c) ? ', key' : ''), t, d: c.summary, l: c.lines, m: mod(c.id),
  u: (uses[c.id] || []).sort((a, b) => b.w - a.w || tier(by[a.to]) - tier(by[b.to])).map(u => ({ to: u.to, verb: u.verb, doc: u.doc })),
  how: Object.fromEntries((usersOf[c.id] || []).map(u => [u, usage(by[u], c).how])) });
const out = mods.map(m => {
  const L = m.local, shift = p => [p[0] + m.x, p[1] + m.y];
  m.mine.filter(c => tier(c) === 0).forEach(c => {
    const o = L.at[c.id], s = m.shape[c.id], cx = Math.round(m.x + o.x), cy = Math.round(m.y + o.y), x = cx + s.mainX, mid = cy + MH / 2;
    nodes[c.id] = { ...describe(c, 0), x, y: cy, w: MW, h: MH, count: s.count, sats: [] };
    for (const side of ['L', 'R']) {
      const col = s.cols[side]; if (!col.length) continue;
      const sx = side === 'L' ? cx : x + MW + RAIL, railX = side === 'L' ? x - RAIL / 2 : x + MW + RAIL / 2, boxEdge = side === 'L' ? sx + SW : sx, mainEdge = side === 'L' ? x : x + MW;
      let y = cy, last = mid;
      col.forEach(gr => {
        labels.push({ x: sx, y, t: LABEL[gr.k] }); y += GLABEL;
        gr.ids.forEach(id => {
          nodes[id] = { ...describe(by[id], tier(by[id])), x: sx, y, w: SW, h: SH, slot: gr.k, host: c.id }; nodes[c.id].sats.push(id);
          const sy = y + SH / 2; rails.push({ pts: [[railX, sy], [boxEdge, sy]], end: gr.k === 'out' ? 'box' : '' }); last = Math.max(last, sy); y += SH + SGAP;
        });
      });
      rails.push({ pts: [[railX, Math.min(mid, cy + GLABEL + SH / 2)], [railX, last]], end: '' });
      rails.push({ pts: [[railX, mid], [mainEdge, mid]], end: col.some(gr => gr.k === 'in') && side === 'L' ? 'main' : '' });
    }
  });
  L.free.forEach(c => { const o = L.at[c.id]; nodes[c.id] = { ...describe(c, tier(c)), x: Math.round(m.x + o.x), y: Math.round(m.y + o.y), w: FW, h: FH, slot: 'between', hosts: place[c.id].hosts }; });
  const groups = L.groups.map(gr => {
    const o = L.at[gr.id], gx = Math.round(m.x + o.x), gy = Math.round(m.y + o.y);
    gr.items.forEach((c, i) => { nodes[c.id] = { ...describe(c, tier(c)), x: gx + GGAP + (i % gr.cols) * (GW + GGAP), y: gy + GHEAD + Math.floor(i / gr.cols) * (GH + GGAP), w: GW, h: GH, slot: gr.kind }; });
    return { label: gr.kind === 'shared' ? 'Shared types' : 'Wiring', x: gx, y: gy, w: gr.w, h: gr.h, n: gr.items.length };
  });
  // A link leaves from the bottom of the cluster; extend it up to the bottom of the main box.
  const edges = L.edges.map(e => { const pts = e.pts.map(shift), a = nodes[e.a]; if (pts[0][1] > a.y + MH) pts.unshift([pts[0][0], a.y + MH]); return { a: e.a, b: e.b, k: e.k, pts }; });
  return { n: m.n, purpose: m.purpose, uses: m.uses, x: m.x, y: m.y, w: m.w, h: m.h, sizes: [m.mine.filter(c => tier(c) === 0).length, m.mine.filter(c => tier(c) > 0).length], groups, edges };
});

const data = { repo: g.repo, rev, w: WORLD_W, h: Math.round(H), head: HEAD, header: MH, modules: out, modEdges, nodes, rails, labels };
const page = fs.readFileSync(path.join(here, 'placed.template.html'), 'utf8').replace('/*DATA*/null', () => JSON.stringify(data).replace(/</g, '\\u003c'));
fs.writeFileSync(path.join(here, 'placed-map.html'), page);
const tally = {}; Object.values(place).forEach(p => { const k = p.kind === 'sat' ? (p.slot === 'behind' ? 'behind a port' : 'beside one class') : p.kind === 'free' ? 'between ' + p.hosts.length + ' classes' : p.kind; tally[k] = (tally[k] || 0) + 1; });
console.log(tally);
console.log('world', data.w, 'x', data.h, '|', out.map(m => m.n + ' ' + m.w + 'x' + m.h).join(' | '));
console.log('missing', classes.filter(c => !nodes[c.id]).map(c => c.name).join(', ') || 'none');
console.log('page', Math.round(fs.statSync(path.join(here, 'placed-map.html')).size / 1024) + ' KB');
