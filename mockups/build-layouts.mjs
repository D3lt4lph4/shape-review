// Lays out the placed map of graph files, once, at build time, so that the review page opens
// without running a layout engine on the phone. Run it after `shape mrs` or `shape snapshot`
// (`shape sync` runs it itself on each repository's folder):
//   node mockups/build-layouts.mjs [<merge request folder> | <graph file>] ...
// For a folder holding index.json, every merge request's graph <id>.json gets <id>.layout.json
// beside it, and layout files of merge requests that are gone are removed. A graph file gets
// <name>.layout.json beside it. A layout that is newer than its graph and was made for the same
// commits is kept. A graph that holds several projects (graph format, "Projects") gets one layout
// per project, since the page shows one project at a time: { version, graph, projects: { <id>: layout } }.
// A folder's project.json (the target branch as it is, from `shape sync`) is laid out like the others. Default: the folder of every repository in viewer/data/repos.json that has an
// index.json, viewer/data/btlr.json and viewer/data/shape.json (those that exist).
import fs from 'node:fs'; import path from 'node:path'; import { fileURLToPath } from 'node:url';
import { placeGraph, LAYOUT_VERSION } from './placed-layout.mjs';
import { splitGraph } from './graph-split.js';
const here = path.dirname(fileURLToPath(import.meta.url)), data = path.join(here, '..', 'viewer', 'data');
const args = process.argv.slice(2).filter(a => a !== '--force'), force = process.argv.includes('--force');
function defaults() {
  let repos = [];
  try { repos = JSON.parse(fs.readFileSync(path.join(data, 'repos.json'), 'utf8')).repos.map(r => path.join(data, r.folder)); } catch { /* no repositories yet */ }
  return [...repos.filter(d => fs.existsSync(path.join(d, 'index.json'))), path.join(data, 'btlr.json'), path.join(data, 'shape.json')].filter(f => fs.existsSync(f));
}
const targets = args.length ? args : defaults();

export const layoutFile = graphFile => graphFile.replace(/\.json$/, '.layout.json');

async function one(file) {
  const out = layoutFile(file);
  const g = JSON.parse(fs.readFileSync(file, 'utf8'));
  const ids = (g.projects || []).map(p => p.id), split = ids.length > 1;
  if (!force && fs.existsSync(out) && fs.statSync(out).mtimeMs >= fs.statSync(file).mtimeMs) {
    try {
      const old = JSON.parse(fs.readFileSync(out, 'utf8'));
      const same = (old.projects ? Object.keys(old.projects).sort().join() : '') === (split ? ids.slice().sort().join() : '');
      if (same && old.version === LAYOUT_VERSION && old.graph.head === g.head.commit && old.graph.base === (g.base ? g.base.commit : null)) { console.log('kept   ' + path.basename(out)); return; }
    } catch { /* rebuilt below */ }
  }
  const t0 = performance.now();
  let layout, what;
  if (split) {
    layout = { version: LAYOUT_VERSION, graph: { base: g.base ? g.base.commit : null, head: g.head.commit }, projects: {} };
    for (const id of ids) layout.projects[id] = await placeGraph(splitGraph(g, id));
    what = ids.length + ' projects';
  } else { layout = await placeGraph(g); what = Object.keys(layout.nodes).length + ' classes, ' + layout.modules.length + ' modules'; }
  const ms = Math.round(performance.now() - t0), text = JSON.stringify(layout);
  fs.writeFileSync(out, text);
  console.log('built  ' + path.basename(out) + '  ' + what + ', ' + ms + ' ms, ' + Math.round(text.length / 1024) + ' KB');
}

for (const t of targets) {
  if (fs.statSync(t).isDirectory()) {
    const index = JSON.parse(fs.readFileSync(path.join(t, 'index.json'), 'utf8'));
    const graphs = index.mrs.map(mr => mr.graph).concat(index.project && fs.existsSync(path.join(t, index.project.graph)) ? [index.project.graph] : []);
    const keep = new Set(graphs.map(layoutFile));
    for (const graph of graphs) await one(path.join(t, graph));
    for (const f of fs.readdirSync(t)) if (f.endsWith('.layout.json') && !keep.has(f)) { fs.unlinkSync(path.join(t, f)); console.log('removed ' + f); }
  } else await one(t);
}
