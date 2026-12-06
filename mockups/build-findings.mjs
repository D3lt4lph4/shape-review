// Builds the findings-first proposal: node mockups/build-findings.mjs [graph file]
// Reads a graph file (docs/graph-format.md), works out a short list of review findings
// by fixed rules, and writes mockups/findings.html with those findings inlined.
import fs from 'node:fs'; import path from 'node:path'; import { fileURLToPath } from 'node:url';
const here = path.dirname(fileURLToPath(import.meta.url));
const src = process.argv[2] || path.join(here, '..', 'viewer', 'data', 'btlr.json');
const g = JSON.parse(fs.readFileSync(src, 'utf8'));

const by = {}; g.nodes.forEach(n => { by[n.id] = n; });
const classes = g.nodes.filter(n => n.kind === 'class');
const root = g.nodes.find(n => n.kind === 'package' && !n.parent);
const links = g.links.filter(l => l.kind === 'depends');
const topOf = id => { let n = by[id]; while (n.parent && n.parent !== root.id) n = by[n.parent]; return n; };
const mod = id => topOf(id).name;
const pkgName = c => c.parent.replace('pkg:' + root.name + '.', '');
const atHead = l => l.status !== 'removed', atBase = l => l.status !== 'added';
const list = a => a.length < 2 ? a.join('') : a.slice(0, -1).join(', ') + ' and ' + a[a.length - 1];
const plural = (n, one, many) => n + ' ' + (n === 1 ? one : many || one + 's');
const num = n => n.toLocaleString('en-US');
const clean = s => (s || '').replace(/\s*\(see [^)]*\)/g, '');
const works = l => l.relations.includes('calls') || l.relations.includes('holds');

// Every class a finding mentions, in the short form the page needs.
const used = {};
const ref = id => { const c = by[id]; used[id] = { n: c.name, m: mod(id), r: c.role || (c.type === 'class' ? '' : c.type), s: c.status, d: clean(c.summary) }; return id; };
const callLabel = l => { const c = (l.calls || []).filter(x => x.status !== 'removed'); return c.length ? c[0].method + '()' + (c.length > 1 ? ' +' + (c.length - 1) : '') : ''; };
const edge = (l, status) => ({ a: ref(l.from), b: ref(l.to), s: status || l.status, t: callLabel(l) });

const findings = [];

// ---- 1. Modules that depend on each other in a loop -------------------------------------
{
  const mods = g.nodes.filter(n => n.kind === 'package' && n.parent === root.id).map(n => n.name);
  const pair = {};
  links.forEach(l => { const a = mod(l.from), b = mod(l.to); if (a === b) return; const e = pair[a + '>' + b] || (pair[a + '>' + b] = { a, b, base: 0, head: 0, added: [] }); if (atBase(l)) e.base++; if (atHead(l)) e.head++; if (l.status === 'added') e.added.push(l); });
  const loops = side => {
    const r = {}; mods.forEach(a => { r[a] = {}; }); Object.values(pair).forEach(e => { if (e[side]) r[e.a][e.b] = true; });
    mods.forEach(k => mods.forEach(i => mods.forEach(j => { if (r[i][k] && r[k][j]) r[i][j] = true; })));
    return a => mods.filter(b => b === a || (r[a][b] && r[b][a]));
  };
  const baseLoop = loops('base'), headLoop = loops('head'), seen = {};
  mods.forEach(m => {
    if (seen[m]) return; const now = headLoop(m); now.forEach(x => { seen[x] = true; }); if (now.length < 2) return;
    const before = now.map(baseLoop).sort((x, y) => y.length - x.length)[0], was = before.length > 1 ? before : [];
    const joined = now.filter(x => !was.includes(x)); if (!joined.length) return;
    const inside = Object.values(pair).filter(e => e.head && now.includes(e.a) && now.includes(e.b));
    findings.push({
      check: true,
      title: plural(now.length, 'module') + ' now depend on each other in a loop' + (was.length ? ', up from ' + was.length : ''),
      text: (was.length ? list(was) + ' already did. ' : '') + 'The branch pulls in ' + list(joined) + '.',
      ring: { nodes: now.map(x => ({ n: x, s: by['pkg:' + root.name + '.' + x].status === 'added' ? 'added' : joined.includes(x) ? 'changed' : 'unchanged' })), edges: inside.map(e => ({ a: e.a, b: e.b, s: e.base ? 'unchanged' : 'added' })) },
      rows: inside.filter(e => !e.base).map(e => { const w = e.added.filter(works), l = (w.length ? w : e.added)[0]; return { mark: 'added', code: e.a + ' → ' + e.b, note: by[l.from].name + ' uses ' + by[l.to].name + (e.added.length > 1 ? ', and ' + plural(e.added.length - 1, 'more link') : '') }; }),
    });
  });
}

// ---- 2. What changes for callers of the REST API -----------------------------------------
{
  const params = sig => { const out = []; let d = 0, cur = ''; const s = sig.slice(sig.indexOf('(') + 1); for (const ch of s) { if (ch === ')' && !d) break; if ('<(['.includes(ch)) d++; if ('>)]'.includes(ch)) d--; if (ch === ',' && !d) { out.push(cur.trim()); cur = ''; } else cur += ch; } if (cur.trim()) out.push(cur.trim()); return out.map(p => ({ name: p.split(' ').pop(), type: p.split(' ').slice(0, -1).join(' ') })); };
  const groups = {}, owners = new Set();
  classes.forEach(c => c.methods.forEach(m => { if (m.http && (m.status === 'added' || m.status === 'removed')) { (groups[m.http.verb + ' ' + m.http.path] ||= {})[m.status] = m; owners.add(c.id); } }));
  const rows = []; let gone = 0, reshaped = 0, fresh = 0;
  Object.entries(groups).forEach(([code, v]) => {
    if (v.added && v.removed) { const a = params(v.added.signature), r = params(v.removed.signature), plus = a.filter(p => !r.some(q => q.name === p.name)), minus = r.filter(p => !a.some(q => q.name === p.name)); reshaped++; rows.push({ mark: 'changed', code, note: [plus.length && 'new parameter ' + list(plus.map(p => p.name)), minus.length && 'no longer takes ' + list(minus.map(p => p.type))].filter(Boolean).join('; ') }); }
    else if (v.removed) { gone++; rows.unshift({ mark: 'removed', code, note: 'removed' }); }
    else { fresh++; rows.push({ mark: 'added', code, note: 'new' }); }
  });
  let lose = 0, gain = 0;
  classes.filter(c => c.role === 'DTO' && c.status === 'changed').forEach(c => {
    const minus = c.fields.filter(f => f.status === 'removed').map(f => f.name), plus = c.fields.filter(f => f.status === 'added').map(f => f.name);
    if (minus.length) { lose++; rows.push({ mark: 'removed', code: c.name, note: 'loses ' + list(minus) }); }
    if (plus.length) { gain++; rows.push({ mark: 'added', code: c.name, note: 'gains ' + list(plus) }); }
  });
  const also = links.filter(l => l.status === 'added' && owners.has(l.from) && l.calls).map(l => by[l.from].name + ' now calls ' + by[l.to].name + '.' + l.calls[0].method + '()');
  const counts = [gone && plural(gone, 'endpoint') + ' removed', reshaped && reshaped + ' with different parameters', fresh && fresh + ' new', lose && plural(lose, 'request body', 'request bodies') + ' with a field removed', gain && plural(gain, 'response') + ' with a field added'].filter(Boolean);
  if (rows.length) findings.push({ check: true, title: 'The REST API changes for its callers', text: list(counts) + '.' + (also.length ? ' ' + also.join('. ') + '.' : ''), rows });
}

// ---- 3. A class that stops doing something itself and asks a new class -------------------
classes.forEach(x => {
  const out = links.filter(l => l.from === x.id);
  out.filter(l => l.status === 'added' && by[l.to].status === 'added').forEach(toNew => {
    const n = by[toNew.to], fromNew = links.filter(l => l.from === n.id && atHead(l));
    const moved = out.filter(l => l.status === 'removed' && fromNew.some(f => f.to === l.to)); if (!moved.length) return;
    const others = links.filter(l => l.to === n.id && l.from !== x.id && atHead(l) && works(l));
    const targets = moved.map(l => l.to);
    findings.push({
      title: x.name + ' no longer reads ' + list(moved.map(l => by[l.to].name)) + ' itself',
      text: 'It asks the new ' + n.name + '. ' + clean(n.summary) + (others.length ? ' ' + list(others.map(l => by[l.from].name)) + (others.length > 1 ? ' use' : ' uses') + ' it too.' : ''),
      figures: [
        { caption: 'On ' + g.base.ref, focus: x.id, rows: [[ref(x.id)], targets.map(ref)], edges: moved.map(l => edge(l)) },
        { caption: 'On this branch', focus: n.id, rows: [[x.id].concat(others.slice(0, 1).map(l => ref(l.from))), [ref(n.id)], targets], edges: [edge(toNew)].concat(others.slice(0, 1).map(l => edge(l)), fromNew.filter(f => targets.includes(f.to)).map(l => edge(l))) },
      ],
    });
  });
});

// ---- 4. A whole new module ---------------------------------------------------------------
const newModules = g.nodes.filter(n => n.kind === 'package' && n.parent === root.id && n.status === 'added');
newModules.forEach(m => {
  const mine = classes.filter(c => topOf(c.id) === m), ids = new Set(mine.map(c => c.id));
  const incoming = links.filter(l => ids.has(l.to) && !ids.has(l.from) && atHead(l) && works(l)); if (!incoming.length) return;
  const count = {}; incoming.forEach(l => { count[l.to] = (count[l.to] || 0) + 1; });
  const entry = by[Object.keys(count).sort((a, b) => count[b] - count[a])[0]];
  const callers = incoming.filter(l => l.to === entry.id).slice(0, 3);
  const relies = links.filter(l => l.from === entry.id && atHead(l) && l.relations.includes('calls') && l.to !== entry.id)
    .sort((a, b) => (b.relations.includes('holds') - a.relations.includes('holds')) || (!ids.has(b.to) - !ids.has(a.to))).slice(0, 3);
  const roles = {}; mine.forEach(c => { const r = c.role || 'plain type'; roles[r] = (roles[r] || 0) + 1; });
  findings.push({
    title: 'A new module, ' + m.name + ', with ' + plural(mine.length, 'class', 'classes'),
    text: clean(entry.summary) + ' Called from ' + list([...new Set(incoming.map(l => mod(l.from)))]) + '. Inside: ' + list(Object.entries(roles).sort((a, b) => b[1] - a[1]).map(([r, n]) => n + ' ' + (n === 1 ? r : r.endsWith('y') ? r.slice(0, -1) + 'ies' : r + 's').toLowerCase())) + '.',
    figures: [{ focus: entry.id, rows: [callers.map(l => ref(l.from)), [ref(entry.id)], relies.map(l => ref(l.to))], edges: callers.concat(relies).map(l => edge(l)) }],
  });
});

// ---- 5. New classes that arrive together inside an existing module -----------------------
{
  const fresh = classes.filter(c => c.status === 'added' && !newModules.includes(topOf(c.id))), group = {};
  fresh.forEach(c => { group[c.id] = c.id; });
  const find = id => group[id] === id ? id : (group[id] = find(group[id]));
  links.forEach(l => { if (l.from in group && l.to in group) group[find(l.from)] = find(l.to); });
  const sets = {}; fresh.forEach(c => { (sets[find(c.id)] ||= []).push(c); });
  Object.values(sets).filter(s => s.length > 1).forEach(s => {
    const ids = new Set(s.map(c => c.id)), incoming = links.filter(l => ids.has(l.to) && !ids.has(l.from) && atHead(l));
    const entry = by[(incoming[0] || { to: s[0].id }).to], rest = s.filter(c => c !== entry).slice(0, 3);
    const users = incoming.filter(l => l.to === entry.id).slice(0, 3);
    const pk = [...new Set(s.map(pkgName))];
    findings.push({
      title: plural(s.length, 'new class', 'new classes') + ' in ' + (pk.length === 1 ? pk[0] : mod(entry.id)),
      text: clean(entry.summary),
      figures: [{ focus: entry.id, rows: [users.map(l => ref(l.from)), [ref(entry.id)], rest.map(c => ref(c.id))], edges: users.map(l => edge(l)).concat(links.filter(l => ids.has(l.from) && ids.has(l.to)).map(l => edge(l))) }],
    });
  });
}

// ---- 6. Where most of the change sits ----------------------------------------------------
{
  const big = classes.filter(c => c.status === 'changed' && c.linesAdded + c.linesRemoved >= 100).sort((a, b) => b.linesAdded + b.linesRemoved - a.linesAdded - a.linesRemoved).slice(0, 4);
  if (big.length) {
    const c = big[0], touched = x => x.methods.filter(m => m.status === 'changed').length, total = classes.reduce((n, x) => n + x.linesAdded + x.linesRemoved, 0);
    findings.push({
      title: c.name + ' is ' + num(c.lines) + ' lines, and ' + touched(c) + ' of its ' + c.methods.length + ' methods change',
      text: plural(big.length, 'class', 'classes') + ' carry ' + Math.round(100 * big.reduce((n, x) => n + x.linesAdded + x.linesRemoved, 0) / total) + '% of the lines the branch adds or removes.',
      bars: big.map(x => { const dep = x.fields.filter(f => f.kind === 'dependency'), nd = dep.filter(f => f.status === 'added').length, ma = x.methods.filter(m => m.status === 'added' && m.kind !== 'constructor').length;
        return { id: ref(x.id), lines: x.lines, plus: x.linesAdded, minus: x.linesRemoved, note: [touched(x) && plural(touched(x), 'method') + ' changed', ma && ma + ' added', nd && plural(nd, 'new dependency', 'new dependencies') + ' (' + dep.length + ' in all)'].filter(Boolean).join(', ') }; }),
    });
  }
}

const count = s => classes.filter(c => c.status === s).length;
const data = {
  repo: g.repo, base: g.base.ref, head: g.head.ref,
  totals: [plural(count('added'), 'class', 'classes') + ' added', count('changed') + ' changed', count('unchanged') + ' untouched'].concat(count('removed') ? [count('removed') + ' removed'] : []),
  nodes: used, findings,
};
const page = fs.readFileSync(path.join(here, 'findings.template.html'), 'utf8').replace('/*DATA*/null', () => JSON.stringify(data).replace(/</g, '\\u003c'));
fs.writeFileSync(path.join(here, 'findings.html'), page);
console.log(findings.map(f => (f.check ? '! ' : '  ') + f.title + '\n      ' + f.text).join('\n'));
