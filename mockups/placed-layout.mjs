// The placed map's layout, worked out from one graph file (docs/graph-format.md) with elkjs.
//   import { placeGraph } from './placed-layout.mjs'; const layout = await placeGraph(graph);
//
// Main classes (controllers, services, repositories, pages, stores, Rust types with behaviour)
// are big boxes. Every other class is placed where it is used:
//   - a satellite box beside the one main class that uses it (inputs left, outputs right),
//   - a satellite of the interface it implements ("behind it"),
//   - a box of its own between the two to four main classes of one module that use it,
//   - a member of its module's shared types (five users or more, or users in several modules),
//     or of its wiring box (nothing uses it: the framework picks it up).
// A module is the package each class names as its `module` (graph format, "Modules"): a package
// right below the root of a language's tree, or a part of one that holds most of its project (in a
// graph written before classes said so, always the former). A back end's modules are
// business modules, so a support class stays in its own module; a front end's folders are layers
// (views, components, stores), so a child component or a type sits beside the page that uses it,
// whatever its folder. Modules are packed in columns toward 5:4, one block of columns per
// language, front end first, with the arrows between modules routed through the gaps. The parts
// of a module that was split (`extract`, `extract::rust`...) get a block of their own, with a
// frame named after the module around it.
//
// The result holds geometry only; the page takes names, roles and statuses from the graph. Classes,
// groups and links are placed within their module; each packing (wide, tall) places the modules
// and routes the arrows between them, and the page picks the one that suits its screen.
import ELK from 'elkjs';
import { moduleLabel } from './graph-split.js';

export const LAYOUT_VERSION = 5;
const MW = 280, MH = 124;                                    // a main box
const SW = 200, SH = 30, SGAP = 5, GLABEL = 17, RAIL = 22;   // a satellite, the label over a group of them, the rail's gap
const FW = 210, FH = 34;                                     // a class between several users
const GW = 200, GH = 36, GHEAD = 34, GGAP = 8;               // boxes inside a shared-types or wiring group
const HEAD = 64, PAD = 24, SHARED_FROM = 5;
const SIDE = { in: 'L', uses: 'L', out: 'R', shows: 'R', throws: 'R', behind: 'R' };
const ORDER = ['in', 'uses', 'out', 'shows', 'throws', 'behind'];
export const SLOT_LABEL = { in: 'takes', out: 'returns', throws: 'throws', uses: 'uses', shows: 'shows', behind: 'behind it' };
const RATIO = 1.25, TALL = 0.6, GAPY = 170, MARGIN = 120, LANE = 16, CHANNEL = 110;

// ---- what kind of box a class gets -------------------------------------------------------------
// 0: a main box; 1: a support class with behaviour; 2: data, a type, an exception.
const MAIN_ROLES = new Set(['REST controller', 'Service', 'Repository', 'HTTP client', 'Component', 'Web filter', 'Error handler',
  'Application entry', 'Scheduler', 'Listener', 'Entry point', 'Use case', 'Rule', 'Port', 'Domain object', 'Page', 'API client', 'Command line']);
const DATA_ROLES = new Set(['DTO', 'Entity', 'Exception', 'Error', 'Carrier']);
function baseTier(c, rendered) {
  if ((c.annotations || []).includes('Key')) return 0;
  const lang = c.lang || 'java', r = c.role || '', t = c.type;
  if (DATA_ROLES.has(r) || t === 'record' || t === 'enum' || t === 'annotation') return 2;
  if (lang === 'typescript') {
    if (r === 'Page' || t === 'store' || t === 'composable' || r === 'API client' || r === 'Service') return 0;
    if (t === 'component') return rendered.has(c.id) ? 1 : 0;
    return t === 'module' || t === 'class' ? 1 : 2;
  }
  if (r === 'Mapper' || r === 'Configuration' || r === 'Adapter' || /Mapper$/.test(c.name)) return 1;
  if (MAIN_ROLES.has(r)) return 0;
  if (lang === 'rust') {
    const work = c.methods.filter(m => m.kind !== 'accessor' && m.kind !== 'constructor').length;
    if (t === 'module') return work ? 0 : 2;
    if (t === 'interface') return 0;
    return work >= 2 ? 0 : 1;
  }
  return t === 'interface' ? 0 : 1;
}
// The partition a main class sits in, top to bottom: what is called from outside first, then what
// does the work, then the ports to the outside, then the domain.
function layer(c) {
  const r = c.role || '', t = c.type;
  if (['REST controller', 'Entry point', 'Web filter', 'Error handler', 'Application entry', 'Page', 'Command line'].includes(r)) return 0;
  if (t === 'component') return 0;
  if (['Repository', 'HTTP client', 'Port', 'API client'].includes(r) || (t === 'interface' && c.lang !== 'typescript')) return 2;
  if (r === 'Domain object') return 3;
  if (c.methods.some(m => m.kind === 'endpoint')) return 0;
  return 1;
}

// ---- the layout ---------------------------------------------------------------------------------
export async function placeGraph(g) {
  const elk = new ELK();
  const by = {}; g.nodes.forEach(n => { by[n.id] = n; });
  const classes = g.nodes.filter(n => n.kind === 'class');
  // Language roots: the topmost packages that have a language (below the common top, if any).
  const rootOf = id => { let p = by[by[id].parent]; while (p && p.parent && by[p.parent] && by[p.parent].lang) p = by[p.parent]; return p; };
  const moduleOf = {};
  classes.forEach(c => {
    if (c.module && by[c.module]) { moduleOf[c.id] = c.module; return; }
    let p = by[c.parent], child = null;
    while (p && p.parent && by[p.parent] && by[p.parent].lang) { child = p; p = by[p.parent]; }
    moduleOf[c.id] = (child || p || { id: c.parent }).id;
  });
  const langOf = c => c.lang || 'java';
  const links = g.links.filter(l => l.kind === 'depends' && by[l.from] && by[l.to] && l.from !== l.to && l.relations.some(r => r !== 'annotated'));
  const rendered = new Set(links.filter(l => l.relations.includes('renders')).map(l => l.to));
  const works = l => ['calls', 'holds', 'implements', 'extends', 'renders', 'requests'].some(r => l.relations.includes(r));
  const linkOf = {}; links.forEach(l => { linkOf[l.from + '>' + l.to] = l; });
  const usersOf = {}; links.forEach(l => { if (langOf(by[l.from]) === langOf(by[l.to])) (usersOf[l.to] ||= []).push(l.from); });
  const tierOf = {}; classes.forEach(c => { tierOf[c.id] = baseTier(c, rendered); });
  const tier = c => tierOf[c.id];

  // How class `u` uses the support class `c`: as a parameter, a return value, a child component...
  function usage(u, c) {
    const re = new RegExp('(^|[^A-Za-z0-9_])' + c.name.replace(/[$]/g, '\\$') + '([^A-Za-z0-9_]|$)'), l = linkOf[u.id + '>' + c.id], r = l ? l.relations : [];
    if (c.role === 'Exception' || c.role === 'Error') return 'throws';
    if (r.includes('renders')) return 'shows';
    let ins = false, outs = false;
    u.methods.forEach(m => {
      const sig = m.signature || '', cut = Math.max(sig.lastIndexOf('): '), sig.lastIndexOf(') -> '));
      const params = cut < 0 ? sig : sig.slice(0, cut + 1), ret = cut < 0 ? '' : sig.slice(cut + 2);
      if (!m.constructor && re.test(params.slice(params.indexOf('(')))) ins = true;
      if (re.test(ret)) outs = true;
    });
    return ins ? 'in' : outs ? 'out' : 'uses';
  }

  // ---- where each support class belongs ----
  // place[id] = { kind: 'sat', host, slot } | { kind: 'free', hosts } | { kind: 'shared' } | { kind: 'wiring' }
  const place = {};
  // A class that implements an interface drawn as a main box of its module sits behind it.
  classes.forEach(c => {
    if (c.type === 'interface' || ['REST controller', 'Page', 'Entry point'].includes(c.role)) return;
    const port = links.find(l => l.from === c.id && (l.relations.includes('implements') || l.relations.includes('extends')) && moduleOf[l.to] === moduleOf[c.id]
      && by[l.to].type === 'interface' && tier(by[l.to]) === 0 && langOf(by[l.to]) !== 'typescript');
    if (port) { place[c.id] = { kind: 'sat', host: port.to, slot: 'behind' }; tierOf[c.id] = Math.max(1, tierOf[c.id]); }
  });
  // A class that extends one already behind an interface goes behind the same interface.
  for (let pass = 0, more = true; more && pass < 6; pass++) {
    more = false;
    classes.forEach(c => {
      if (place[c.id] || c.type === 'interface') return;
      const up = links.find(l => l.from === c.id && (l.relations.includes('extends') || l.relations.includes('implements')) && place[l.to] && place[l.to].slot === 'behind' && moduleOf[l.to] === moduleOf[c.id]);
      if (up) { place[c.id] = { kind: 'sat', host: place[up.to].host, slot: 'behind' }; tierOf[c.id] = Math.max(1, tierOf[c.id]); more = true; }
    });
  }
  const hostsOf = p => p.kind === 'sat' ? [[p.host, p.slot === 'behind' ? 'behind' : p.slot]] : p.kind === 'free' ? p.hosts.map(h => [h, 'uses']) : [];
  const rest = classes.filter(c => tier(c) > 0 && !place[c.id]);
  // Users that count: the same module for a back end, the same language for a front end.
  const near = (u, c) => langOf(u) === 'typescript' ? langOf(c) === 'typescript' : moduleOf[u.id] === moduleOf[c.id];
  for (let pass = 0, moved = true; moved && pass < 12; pass++) {
    moved = false;
    for (const c of rest) {
      if (place[c.id]) continue;
      const all = [...new Set(usersOf[c.id] || [])], users = all.map(u => by[u]).filter(u => near(u, c)), hosts = {};
      let waiting = false;
      if (!users.length) { place[c.id] = { kind: all.length ? 'shared' : 'wiring' }; moved = true; continue; }
      if (all.length >= SHARED_FROM) { place[c.id] = { kind: 'shared' }; moved = true; continue; }
      for (const u of users) {
        if (tier(u) === 0) { hosts[u.id] ||= usage(u, c); continue; }
        const p = place[u.id]; if (!p) { waiting = true; break; }
        // Beside the main class its user stands beside: behind it too, or as what it is to its user.
        hostsOf(p).forEach(([h, k]) => { hosts[h] ||= k === 'behind' ? 'behind' : usage(u, c); });
      }
      if (waiting && pass < 10) continue;
      const ids = Object.keys(hosts).filter(h => h !== c.id);
      const oneModule = ids.every(h => moduleOf[h] === moduleOf[ids[0]]);
      place[c.id] = !ids.length || ids.length >= SHARED_FROM || !oneModule ? { kind: 'shared' }
        : ids.length === 1 ? { kind: 'sat', host: ids[0], slot: hosts[ids[0]] } : { kind: 'free', hosts: ids };
      moved = true;
    }
  }
  rest.forEach(c => { place[c.id] ||= { kind: 'shared' }; });
  // The module a class is drawn in: its host's for a satellite or a free box, its own otherwise.
  const drawnIn = c => { const p = place[c.id]; return p && p.kind === 'sat' ? moduleOf[p.host] : p && p.kind === 'free' ? moduleOf[p.hosts[0]] : moduleOf[c.id]; };

  // ---- modules ----
  const modIds = [...new Set(classes.map(drawnIn))];
  const mods = modIds.map(id => ({ id, n: moduleLabel(by, id), lang: langOf(classes.find(c => moduleOf[c.id] === id) || {}), mine: classes.filter(c => drawnIn(c) === id) }));
  const modBy = {}; mods.forEach(m => { modBy[m.id] = m; });
  const LAYOUT = { 'elk.algorithm': 'layered', 'elk.separateConnectedComponents': 'false', 'elk.direction': 'DOWN', 'elk.edgeRouting': 'ORTHOGONAL', 'elk.layered.nodePlacement.strategy': 'NETWORK_SIMPLEX' };
  const points = e => { const s = e.sections[0]; return [s.startPoint].concat(s.bendPoints || [], [s.endPoint]).map(p => [Math.round(p.x), Math.round(p.y)]); };

  // A main class and its satellites form one cluster: satellites in a column on each side.
  function cluster(c) {
    const held = {}; Object.entries(place).forEach(([id, p]) => { if (p.kind === 'sat' && p.host === c.id) (held[p.slot] ||= []).push(id); });
    const cols = { L: [], R: [] };
    ORDER.forEach(k => { if (held[k]) cols[SIDE[k]].push({ k, ids: held[k].sort((a, b) => tier(by[a]) - tier(by[b]) || by[a].name.localeCompare(by[b].name)) }); });
    for (const [a, b] of [['L', 'R'], ['R', 'L']]) if (!cols[a].length && cols[b].length > 1) cols[a].push(cols[b].pop());
    const height = col => col.reduce((y, gr) => y + GLABEL + gr.ids.length * (SH + SGAP), 0);
    const left = cols.L.length ? SW + RAIL : 0, right = cols.R.length ? SW + RAIL : 0;
    return { cols, mainX: left, w: left + MW + right, h: Math.max(MH, height(cols.L), height(cols.R)) };
  }
  for (const m of mods) {
    const main = m.mine.filter(c => tier(c) === 0), ids = new Set(main.map(c => c.id));
    m.shape = {}; main.forEach(c => { m.shape[c.id] = cluster(c); });
    const children = main.map(c => { const s = m.shape[c.id], px = s.mainX + MW / 2; return { id: c.id, width: s.w, height: s.h,
      ports: [{ id: c.id + ':n', x: px, y: 0, width: 0, height: 0, layoutOptions: { 'elk.port.side': 'NORTH' } }, { id: c.id + ':s', x: px, y: s.h, width: 0, height: 0, layoutOptions: { 'elk.port.side': 'SOUTH' } }],
      layoutOptions: { 'elk.partitioning.partition': String(layer(c)), 'elk.portConstraints': 'FIXED_POS' } }; });
    const free = m.mine.filter(c => tier(c) > 0 && place[c.id].kind === 'free');
    free.forEach(c => children.push({ id: c.id, width: FW, height: FH, layoutOptions: { 'elk.partitioning.partition': String(Math.max(...place[c.id].hosts.map(h => layer(by[h])))) } }));
    const groups = ['shared', 'wiring'].map((kind, i) => {
      const items = m.mine.filter(c => tier(c) > 0 && place[c.id].kind === kind).sort((x, y) => (x.role || '').localeCompare(y.role || '') || x.name.localeCompare(y.name)); if (!items.length) return null;
      const cols = Math.min(items.length, 4), rows = Math.ceil(items.length / cols);
      return { kind, items, cols, id: 'grp:' + m.id + ':' + kind, part: 4 + i, w: cols * GW + (cols + 1) * GGAP, h: GHEAD + rows * (GH + GGAP) + GGAP };
    }).filter(Boolean);
    groups.forEach(gr => children.push({ id: gr.id, width: gr.w, height: gr.h, layoutOptions: { 'elk.partitioning.partition': String(gr.part) } }));
    const inner = links.filter(l => ids.has(l.from) && ids.has(l.to) && works(l) && by[l.to].role !== 'Domain object').map(l => ({ a: l.from, b: l.to, k: 'call' }));
    free.forEach(c => place[c.id].hosts.forEach(h => inner.push({ a: h, b: c.id, k: 'share' })));
    const out = await elk.layout({
      id: 'm', children, edges: inner.map((e, i) => ({ id: 'e' + i, sources: [e.a + ':s'], targets: [e.k === 'call' ? e.b + ':n' : e.b] })),
      layoutOptions: { ...LAYOUT, 'elk.partitioning.activate': 'true', 'elk.spacing.nodeNode': '34', 'elk.layered.spacing.nodeNodeBetweenLayers': '56', 'elk.spacing.edgeNode': '20', 'elk.spacing.edgeEdge': '12', 'elk.padding': '[top=' + (HEAD + PAD) + ',left=' + PAD + ',bottom=' + PAD + ',right=' + PAD + ']' },
    });
    m.w = Math.max(Math.round(out.width), 2 * PAD + MW); m.h = Math.round(out.height);
    const at = {}; out.children.forEach(c => { at[c.id] = c; });
    m.local = { at, free, groups, edges: (out.edges || []).map((e, i) => ({ ...inner[i], pts: points(e) })) };
  }

  // ---- the modules against each other ----
  // Arrows between modules: from the class links between them, at either side. Each says whether
  // the branch adds it (every link behind it added) or removes it, and whether it is a request
  // from a front end to a back end.
  const actual = {};
  links.forEach(l => {
    const a = drawnInId(l.from), b = drawnInId(l.to); if (a === b || !works(l)) return;
    (actual[a + '>' + b] ||= []).push(l);
  });
  function drawnInId(id) { return drawnIn(by[id]); }
  const modEdges = Object.entries(actual).map(([k, ls]) => {
    const [a, b] = k.split('>');
    const st = ls.every(l => l.status === 'added') ? 'added' : ls.every(l => l.status === 'removed') ? 'removed' : 'unchanged';
    // How many of the links are inheritance: a class of one module implements or extends one of the other.
    const inh = ls.filter(l => l.relations.includes('implements') || l.relations.includes('extends')).length;
    return { a, b, st, k: ls.every(l => l.relations.includes('requests')) ? 'requests' : 'uses', n: ls.length, inh };
  });
  // Dependency depth within a language, for the order of the columns.
  const deps = {}; modEdges.forEach(e => { if (modBy[e.a].lang === modBy[e.b].lang) (deps[e.a] ||= []).push(e.b); });
  const depthMemo = {};
  const depth = (id, seen = new Set()) => { if (id in depthMemo) return depthMemo[id]; if (seen.has(id)) return 0; seen.add(id); const d = (deps[id] || []).length ? 1 + Math.max(...deps[id].map(x => depth(x, seen))) : 0; seen.delete(id); return (depthMemo[id] = d); };
  // One block of columns per language: the front end (which calls the others) first.
  const LANG_ORDER = ['typescript', 'java', 'rust'];
  const langs = [...new Set(mods.map(m => m.lang))].sort((x, y) => LANG_ORDER.indexOf(x) - LANG_ORDER.indexOf(y));
  const ordered = lang => mods.filter(m => m.lang === lang).sort((x, y) => depth(y.id) - depth(x.id) || y.w * y.h - x.w * x.h);
  // A module that was split into parts is a family: the package right below the root that they all
  // sit in. Each language's other modules make one block of columns, and each family its own.
  const topOf = id => { const p = by[id]; let top = id; if (p) for (let q = by[p.parent]; q && q.parent && by[q.parent] && by[q.parent].lang; q = by[q.parent]) top = q.id; return top; };
  const members = {}; mods.forEach(m => { m.top = topOf(m.id); members[m.top] = (members[m.top] || 0) + 1; });
  // Inside its family's frame a part goes by its own name: the frame says the rest.
  mods.forEach(m => { if (members[m.top] > 1 && by[m.id]) m.n = by[m.id].name; });
  const sets = [];
  langs.forEach(lang => {
    const mine = ordered(lang), plain = mine.filter(m => members[m.top] < 2);
    if (plain.length) sets.push({ lang, list: plain });
    [...new Set(mine.filter(m => members[m.top] > 1).map(m => m.top))].forEach(top => sets.push({ lang, top, list: mine.filter(m => m.top === top) }));
  });
  // Places the modules in columns for a picture of about this width to height, with the arrows
  // between them.
  function arrange(ratio) {
    const pack = (list, n) => { const cols = Array.from({ length: n }, () => ({ items: [], h: 0, w: 0 })); list.forEach(m => { const c = cols.reduce((x, y) => y.h < x.h ? y : x); c.items.push(m); c.h += m.h + GAPY; c.w = Math.max(c.w, m.w); }); return cols.filter(c => c.items.length); };
    const shapeOf = cols => (cols.reduce((w, c) => w + c.w, 0) + (cols.length + 1) * 2 * CHANNEL) / (Math.max(...cols.map(c => c.h)) - GAPY + 2 * MARGIN);
    // Try every count of columns per block (up to five each, three for a family) and keep the one closest to the ratio.
    let best = null;
    (function tryCounts(i, chosen) {
      if (i === sets.length) {
        // Closest to the ratio, without leaving much of the picture empty.
        const cols = chosen.flat(), W = cols.reduce((w, c) => w + c.w, 0) + (cols.length + 1) * 2 * CHANNEL, Hh = Math.max(...cols.map(c => c.h)) - GAPY + 2 * MARGIN;
        const fill = mods.reduce((a, m) => a + m.w * m.h, 0) / (W * Hh), score = Math.abs(Math.log(shapeOf(cols) / ratio)) + 2 * (1 - fill);
        if (!best || score < best.score) best = { score, blocks: chosen.slice() };
        return;
      }
      const list = sets[i].list;
      for (let n = 1; n <= Math.min(sets[i].top ? 3 : 5, list.length); n++) tryCounts(i + 1, chosen.concat([pack(list, n)]));
    })(0, []);
    const blocks = best ? best.blocks : [];
    const cols = blocks.flat();
    cols.forEach((c, i) => { let y = MARGIN; c.gaps = [MARGIN / 2]; c.items.forEach(m => { m.col = i; m.y = y; y += m.h + GAPY; c.gaps.push(y - GAPY / 2); }); });
    const H = Math.max(...cols.map(c => c.gaps[c.gaps.length - 1])) + MARGIN / 2;

    // Plan each arrow: the side it leaves from, the gaps between columns it runs down, and where it
    // crosses a column that lies between its two ends.
    const lanes = {}, lane = (k, e) => { (lanes[k] ||= []).push(e); };
    const plans = modEdges.map((e, i) => {
      const A = modBy[e.a], B = modBy[e.b], a = A.col, b = B.col, plan = { e, A, B, chans: [], cross: [] };
      const y = (A.y + A.h / 2 + B.y + B.h / 2) / 2;
      if (a === b) { const left = (lanes['c' + a] || []).length < (lanes['c' + (a + 1)] || []).length; plan.from = plan.to = left ? 'L' : 'R'; plan.chans = [left ? a : a + 1]; }
      else {
        const dir = a < b ? 1 : -1; plan.from = dir > 0 ? 'R' : 'L'; plan.to = dir > 0 ? 'L' : 'R';
        for (let c = a; c !== b; c += dir) { plan.chans.push(dir > 0 ? c + 1 : c); if (c !== a) { const gaps = cols[c].gaps, gi = gaps.reduce((bst, gy, k) => Math.abs(gy - y) < Math.abs(gaps[bst] - y) ? k : bst, 0); plan.cross.push({ col: c, g: gi }); lane('g' + c + ':' + gi, i); } }
      }
      plan.chans.forEach(c => lane('c' + c, i)); lane('p' + e.a + plan.from, i); lane('p' + e.b + plan.to, i);
      return plan;
    });
    const slot = (k, i) => { const list = lanes[k]; return (list.indexOf(i) - (list.length - 1) / 2) * LANE; };
    const width = c => Math.max(CHANNEL, ((lanes['c' + c] || []).length + 1) * LANE + 60);
    let cursor = 0; const chanX = [];
    cols.forEach((c, i) => { chanX.push(cursor + width(i) / 2); cursor += width(i); c.x = cursor; c.items.forEach(m => { m.x = Math.round(cursor + (c.w - m.w) / 2); }); cursor += c.w; });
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
      p.e.pts = pts.filter((q, k) => !k || q[0] !== pts[k - 1][0] || q[1] !== pts[k - 1][1]);
    });
    // A frame around each language's columns, when there are several languages, and one around
    // the parts of each module that was split, named after it.
    const span = blk => ({ x0: Math.min(...blk.map(c => c.x)), x1: Math.max(...blk.map(c => c.x + c.w)), y1: Math.max(...blk.map(c => c.gaps[c.gaps.length - 1])) });
    const regions = langs.length < 2 ? [] : langs.map(lang => {
      const blk = blocks.filter((b, i) => sets[i].lang === lang).flat(), s = span(blk);
      const root = rootOf(blk[0].items[0].mine[0].id);
      return { lang, n: root ? root.name : lang, x: s.x0 - 40, y: MARGIN / 2 - 10, w: s.x1 - s.x0 + 80, h: s.y1 - MARGIN / 2 + 10 };
    });
    sets.forEach((set, i) => {
      if (!set.top) return;
      const s = span(blocks[i]), y = MARGIN / 2 + 26;
      regions.push({ lang: set.lang, kind: 'family', n: moduleLabel(by, set.top), x: s.x0 - 24, y, w: s.x1 - s.x0 + 48, h: s.y1 - 18 - y });
    });

    const pts = modEdges.map(e => e.pts);
    return { ratio, w: WORLD_W, h: Math.round(H), at: mods.map(m => [m.x, m.y]), regions, modEdges: modEdges.map((e, i) => ({ a: e.a, b: e.b, st: e.st, k: e.k, n: e.n, ...(e.inh ? { inh: e.inh } : {}), pts: pts[i] })) };
  }
  // A wide picture for a desktop screen (toward 5:4), a tall one for a phone held upright.
  const packings = [arrange(RATIO), arrange(TALL)];
  mods.forEach(m => { m.x = 0; m.y = 0; });

  // ---- everything in the coordinates of its module ----
  const nodes = {}, rails = [], labels = [];
  const outMods = mods.map((m, mi) => {
    const L = m.local, shift = p => [p[0] + m.x, p[1] + m.y];
    m.mine.filter(c => tier(c) === 0).forEach(c => {
      const o = L.at[c.id], s = m.shape[c.id], cx = Math.round(m.x + o.x), cy = Math.round(m.y + o.y), x = cx + s.mainX, mid = cy + MH / 2;
      nodes[c.id] = { x, y: cy, w: MW, h: MH, t: 0, m: mi, sats: [] };
      for (const side of ['L', 'R']) {
        const col = s.cols[side]; if (!col.length) continue;
        const sx = side === 'L' ? cx : x + MW + RAIL, railX = side === 'L' ? x - RAIL / 2 : x + MW + RAIL / 2, boxEdge = side === 'L' ? sx + SW : sx, mainEdge = side === 'L' ? x : x + MW;
        let y = cy, last = mid;
        col.forEach(gr => {
          labels.push({ m: mi, x: sx, y, t: SLOT_LABEL[gr.k] }); y += GLABEL;
          gr.ids.forEach(id => {
            nodes[id] = { x: sx, y, w: SW, h: SH, t: tier(by[id]), m: mi, slot: gr.k, host: c.id }; nodes[c.id].sats.push(id);
            const sy = y + SH / 2; rails.push({ m: mi, pts: [[railX, sy], [boxEdge, sy]], end: gr.k === 'out' ? 'box' : '' }); last = Math.max(last, sy); y += SH + SGAP;
          });
        });
        rails.push({ m: mi, pts: [[railX, Math.min(mid, cy + GLABEL + SH / 2)], [railX, last]], end: '' });
        rails.push({ m: mi, pts: [[railX, mid], [mainEdge, mid]], end: col.some(gr => gr.k === 'in') && side === 'L' ? 'main' : '' });
      }
    });
    L.free.forEach(c => { const o = L.at[c.id]; nodes[c.id] = { x: Math.round(m.x + o.x), y: Math.round(m.y + o.y), w: FW, h: FH, t: tier(c), m: mi, slot: 'between', hosts: place[c.id].hosts }; });
    const groups = L.groups.map(gr => {
      const o = L.at[gr.id], gx = Math.round(m.x + o.x), gy = Math.round(m.y + o.y);
      gr.items.forEach((c, i) => { nodes[c.id] = { x: gx + GGAP + (i % gr.cols) * (GW + GGAP), y: gy + GHEAD + Math.floor(i / gr.cols) * (GH + GGAP), w: GW, h: GH, t: tier(c), m: mi, slot: gr.kind }; });
      return { kind: gr.kind, x: gx, y: gy, w: gr.w, h: gr.h, n: gr.items.length };
    });
    // A link leaves from the bottom of the cluster; extend it up to the bottom of the main box.
    const edges = L.edges.map(e => { const pts = e.pts.map(shift), a = nodes[e.a]; if (a && pts[0][1] > a.y + MH) pts.unshift([pts[0][0], a.y + MH]); return { a: e.a, b: e.b, k: e.k, pts }; });
    return { id: m.id, n: m.n, lang: m.lang, w: m.w, h: m.h, groups, edges };
  });
  return {
    version: LAYOUT_VERSION, graph: { base: g.base ? g.base.commit : null, head: g.head.commit },
    head: HEAD, mainH: MH, modules: outMods, nodes, rails, labels, packings,
  };
}
