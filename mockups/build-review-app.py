"""Assembles the review page, mockups/review-app.html, from its parts:

- mr-list.html        the shell: the bar, the repositories, the merge requests of each and the
                      project on its target branch, one project of a repository at a time
                      (graph-split.js), the export menu, the review mark and note;
- help.html           how each language is read, one page per language;
- settings.html       the settings screen (repositories, platforms and their tokens, sync), shown
                      to those who may change the settings;
- findings-list.html  the Findings tab: what to look at first (computed by shape, see
                      docs/graph-format.md, "Findings");
- call-stack.html     the Entry points tab: entry points, call stacks, complexity, source
                      (RV.startCs, started on each graph shown);
- model-view.html     the Model tab, shown when the graph has a functional model: its state only,
                      the variables one by one or all in one picture, its HTTP contract, and its rules;
- variable-parts.html the class diagram a variable of the Model tab opens into (which part hangs
                      under which, and where the links run: variable-parts.js);
- full-state.html     every variable of a model with its parts in one picture (which cell each box
                      stands in: full-state-cells.js; the arrows of the links and their names:
                      link-routes.js and link-labels.js; the drawing: full-state-layout.js);
- links-between-parts.js  the references and the matches between parts, as both of these draw them;
- shown-link-kinds.js which of these two kinds the whole state draws (the switches in the bar);
- moved-box-places.js where the boxes of the whole state dragged by hand stand;
- lines-around-moved-boxes.js  its lines routed anew once boxes were moved;
- http-contract.html  the HTTP contract of a model: who acts, the routes and what each comes from (which rows
                      there are: http-contract-rows.js; where they stand: http-contract-layout.js);
- model-rules.html    the rules of a model: each with the variables it reads and what covers it (which rows there
                      are: model-rules-rows.js; where they stand: model-rules-layout.js);
- http-route.js       a route as the HTTP contract and the sheet of an element both write it;
- lines-through-lanes.js  the actors of the HTTP contract and their lines to the next column;
- boxes-and-lines.js  the boxes of these last two, measured and put in their places, and their lines;
- part-box.js         the box of a variable or a part, in all four of these;
- cover.js            how far an element of the model is verified;
- missing-code.js     the code or the test that the model names and that is not there;
- model-link-kind.js  the links from an action or a rule to the variables;
- what-holds-a-guard.js  what holds the guards of an action, and whether an assumption is enforced;
- state-findings.js   which findings are left out, being about what the Model tab does not draw;
- pan-and-zoom.js     moving over the map and over the whole state;
- placed.html         the Map tab: the placed map, laid out in the browser by layout-worker.js.

It also writes mockups/layout-worker.js, the Web Worker that lays out a map in the browser:
elkjs (mockups/node_modules, `npm install` in mockups), graph-split.js, placed-layout.mjs and
model-layout.mjs (mockups/test/layout-worker.test.mjs checks it against the two layouts run in Node). The service
serves both files (src/service/page.rs). The page saves itself as one file that opens with no
network (its export "Whole page · HTML").

    python mockups/build-review-app.py
"""
import os, re
NL = chr(10)
M = os.path.dirname(os.path.abspath(__file__)).replace(os.sep, '/') + '/'
def read(name): return open(M + name, encoding='utf-8').read()
cs, mr, pm, fd, st, hp, md, vp, fs, hc, ru = read('call-stack.html'), read('mr-list.html'), read('placed.html'), read('findings-list.html'), read('settings.html'), read('help.html'), read('model-view.html'), read('variable-parts.html'), read('full-state.html'), read('http-contract.html'), read('model-rules.html')
split_js = read('graph-split.js').replace('export { splitGraph, moduleLabel };' + NL, '')
assert 'export' not in split_js
def without_modules(js):
    """A module as a plain script: without the lines that take from other modules or give to them."""
    js = re.sub(r'^(import|export) \{[^}]*\}.*;\n', '', js, flags=re.M)
    assert not re.search(r'^(import|export)\b', js, re.M)
    return js
links_between_parts_js = without_modules(read('links-between-parts.js'))
shown_link_kinds_js = without_modules(read('shown-link-kinds.js'))
variable_parts_js = without_modules(read('variable-parts.js'))
state_findings_js = without_modules(read('state-findings.js'))
what_holds_a_guard_js = without_modules(read('what-holds-a-guard.js'))
pan_and_zoom_js, part_box_js, boxes_and_lines_js = read('pan-and-zoom.js'), read('part-box.js'), read('boxes-and-lines.js')
model_words_js = ''.join(without_modules(read(name)) for name in ['cover.js', 'missing-code.js', 'model-link-kind.js'])
# The layout keeps the names of its own parts to itself.
full_state_layout_js = ('var { arrangeFullState, placeFullState, movedBoxPlaces, drawingWithMovedBoxes } = (function () {' + NL
    + ''.join(without_modules(read(name)) for name in ['full-state-cells.js', 'link-routes.js', 'link-labels.js', 'full-state-layout.js', 'moved-box-places.js'])
    # In a scope of its own: it has names that the layout also uses.
    + 'var drawingWithMovedBoxes = (function () {' + NL + without_modules(read('lines-around-moved-boxes.js')) + 'return drawingWithMovedBoxes;' + NL + '})();' + NL
    + 'return { arrangeFullState, placeFullState, movedBoxPlaces, drawingWithMovedBoxes };' + NL + '})();' + NL)
def in_own_scope(js, given_names):
    """A plain script that gives only these names to the page: the layouts have others in common."""
    names = '{ ' + ', '.join(given_names) + ' }'
    return 'var ' + names + ' = (function () {' + NL + js + 'return ' + names + ';' + NL + '})();' + NL
lines_through_lanes_js = in_own_scope(without_modules(read('lines-through-lanes.js')), ['widthOfLanes', 'placeStartBoxes', 'linesThroughLanes'])
http_contract_rows_js = without_modules(read('http-contract-rows.js')) + read('http-route.js')
http_contract_layout_js = in_own_scope(without_modules(read('http-contract-layout.js')), ['contractColumns', 'placeHttpContract'])
model_rules_rows_js = without_modules(read('model-rules-rows.js'))
model_rules_layout_js = in_own_scope(without_modules(read('model-rules-layout.js')), ['ruleColumns', 'placeModelRules'])
layout_js = read('placed-layout.mjs')
model_layout_js = read('model-layout.mjs')
LAYOUT_VERSION = re.search(r'^export const LAYOUT_VERSION = (\d+);$', layout_js, re.M).group(1)

def parts(s):
    css = re.search(r'<style>\n(.*?)</style>', s, re.S).group(1)
    js = re.search(r'<script>\n(.*?)</script>', s, re.S).group(1)
    html = re.search(r'</style>\n(.*?)<script>', s, re.S).group(1)
    return css, html, js

def sub(s, pairs):
    for a, b in pairs:
        assert s.count(a) == 1, (s.count(a), a)
        s = s.replace(a, b)
    return s

cs_css, cs_html, cs_js = parts(cs)
mr_css, mr_html, mr_js = parts(mr)
pm_css, pm_html, pm_js = parts(pm)
# The map keeps layouts in the browser under the version of the code that made them.
pm_js = sub(pm_js, [('var LAYOUT_VERSION = 0;', 'var LAYOUT_VERSION = ' + LAYOUT_VERSION + ';')])
fd_css, fd_html, fd_js = parts(fd)
md_css, md_html, md_js = parts(md)
vp_css, vp_html, vp_js = parts(vp)
assert not vp_html.strip()
fs_css, fs_html, fs_js = parts(fs)
assert not fs_html.strip()
hc_css, hc_html, hc_js = parts(hc)
assert not hc_html.strip()
ru_css, ru_html, ru_js = parts(ru)
assert not ru_html.strip()
st_css, st_html, st_js = parts(st)
assert not st_html.strip()
hp_css, hp_html, hp_js = parts(hp)
assert not hp_html.strip()

# ---------------- call stacks ----------------
cs_js = sub(cs_js, [
    ("    var ep = params.get('ep');", "    RV.loaded();\n    var ep = params.get('ep');"),
    ("  function stack(c, m, aim) {\n    host.textContent = '';",
     "  function stack(c, m, aim) {\n    host.textContent = ''; cur = { c: c, m: m };"),
    ("    var tree = el('div', 'cs-tree'); host.appendChild(tree);",
     "    var show = el('button', 'cs-map cs-mapall', 'Show this stack on the map'); show.onclick = function () { onMap(null); }; host.appendChild(show);\n"
     "    var tree = el('div', 'cs-tree'); host.appendChild(tree);"),
    ("    box.appendChild(row);\n",
     "    if (s.own || !depth) box.appendChild(row);\n"
     "    else { var line = el('div', 'cs-line'); line.appendChild(row); var mb = el('button', 'cs-map', 'map'); mb.onclick = function () { onMap(s.cls.id); }; line.appendChild(mb); box.appendChild(line); }\n"),
])
a = cs_js.index("  function list() {")
cs_js = cs_js[:a] + r'''  // Every class and call below an entry point, for showing the stack on the map.
  var cur = null, reach = null;
  function collect(c, m) {
    var nodes = {}, calls = [], seen = {};
    (function walk(c, m) {
      nodes[c.id] = 1; if (!m) return; var key = c.id + '#' + m.name; if (seen[key]) return; seen[key] = 1;
      steps(c, m).steps.forEach(function (s) { if (!s.own) calls.push({ from: c.id, to: s.cls.id, m: s.name, st: s.call, via: s.via }); walk(s.cls, s.m); });
    })(c, m);
    return { nodes: nodes, list: calls, root: c.id };
  }
  function title(c, m) { return (verb(m) ? verb(m) + ' ' : '') + epName(c, m, true); }
  function onMap(focus) { if (!cur) return; var t = collect(cur.c, cur.m); t.title = title(cur.c, cur.m); t.focus = focus; RV.tab('om'); RV.trace(t); }
  RV.showStackOnMap = onMap;
  // A step named by a path from the graph file (a finding): its stack, opened down to it.
  RV.openPath = function (path) {
    var p = path[0].split('#'), c = byId[p[0]], m = c && method(c, p[1]); if (!m) return;
    RV.tab('cs'); stack(c, m, path);
  };
  RV.reaching = function (id) {
    if (!reach) {
      reach = {};
      classes.forEach(function (c) { c.methods.forEach(function (m) {
        if (m.kind !== 'endpoint' || m.status === 'removed') return;
        Object.keys(collect(c, m).nodes).forEach(function (k) { (reach[k] || (reach[k] = [])).push({ c: c, m: m }); });
      }); });
    }
    // Requests, pages and user actions first; hooks, watchers and child events after them.
    var found = (reach[id] || []).slice().sort(function (a, b) { return (isRequest(b.m) - isRequest(a.m)) || rank(a.m) - rank(b.m); });
    return found.map(function (e) { return { label: title(e.c, e.m), open: function () { RV.tab('cs'); stack(e.c, e.m); window.scrollTo(0, 0); } }; });
  };

''' + cs_js[a:]
cs_css += '''  .cs .cs-ep { padding: 9px 10px; border: 1px solid #1f426f; background: #0d2b50; }
  .cs-line { display: flex; align-items: flex-start; gap: 6px; } .cs-line .cs-row { flex: 1; min-width: 0; width: auto; }
  .cs .cs-map { color: #9db8d9; font-size: 11px; border: 1px solid #1f426f; border-radius: 10px; padding: 1px 8px; margin-top: 6px; flex: none; }
  .cs .cs-mapall { font-size: 13px; padding: 6px 12px; margin: 0 0 12px; border-color: #3d6396; color: #e6f0ff; border-radius: 8px; }
'''

page = '''<!doctype html>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Shape Review</title>
<style>
  /* --bar: the bar across the top (computer); --foot: the bar along the bottom (phone); --navh: the bar
     inside a merge request or a project; --sub: the strip that picks one project of the repository. */
  body { margin: 0; background: #0b2545; --bar: 0px; --foot: 56px; --navh: 0px; --sub: 0px; --top: calc(var(--bar) + var(--navh) + var(--sub) + 44px); }
  body.rv-in { --navh: 36px; } body.rv-subs { --sub: 38px; } body.rv-single { --foot: 0px; }
  @media (min-width: 900px) { body { --bar: 48px; --foot: 0px; } body.rv-single { --bar: 0px; } }
  .rv-tabs { position: fixed; top: calc(var(--top) - 44px); left: 0; right: 0; height: 44px; z-index: 5; display: flex; background: #0b2545; border-bottom: 1px solid #1f426f;
             font-family: "IBM Plex Sans", system-ui, -apple-system, "Segoe UI", sans-serif; }
  .rv-tabs button { flex: 1; font: inherit; font-size: 14px; font-weight: 600; color: #9db8d9; background: none; border: 0; border-bottom: 2px solid transparent; cursor: pointer; }
  .rv-tabs button[aria-pressed="true"] { color: #e6f0ff; border-bottom-color: #7ee0c3; }
  #rv-fd, #rv-cs, #rv-md { padding-top: var(--top); padding-bottom: var(--foot); } #rv-fd.off, #rv-cs.off, #rv-md.off { display: none; }
  .rv-tabs [data-tab="md"] { display: none; } .rv-model .rv-tabs [data-tab="md"] { display: block; }
  #rv-om { position: fixed; top: var(--top); left: 0; right: 0; bottom: var(--foot); } #rv-om.off { visibility: hidden; pointer-events: none; }
  .rv-listing .rv-tabs, .rv-listing #rv-cs, .rv-listing #rv-fd, .rv-listing #rv-md { display: none; } .rv-listing #rv-om { visibility: hidden; pointer-events: none; }
''' + fd_css + pm_css + cs_css + mr_css + st_css + hp_css + md_css + vp_css + fs_css + hc_css + ru_css + '''  #rv-om .pm { height: 100%; } #rv-cs .cs, #rv-fd .fd, #rv-md .mv { min-height: calc(100vh - var(--top)); }
  #rv-md .mv-whole { min-height: 0; padding-bottom: 0; }
  /* A wide screen: the findings (or the overview) stay on the left, the other tabs beside them. */
  @media (min-width: 1100px) {
    body:not(.rv-listing) #rv-fd, body:not(.rv-listing) #rv-fd.off { display: block; position: fixed; left: 0; top: calc(var(--top) - 44px); bottom: 0; width: 400px; box-sizing: border-box; overflow: auto; padding: 0; border-right: 1px solid #1f426f; z-index: 4; }
    body:not(.rv-listing) #rv-fd .fd { min-height: 100%; }
    body:not(.rv-listing) .rv-tabs { left: 400px; } .rv-tabs [data-tab="fd"] { display: none; }
    body:not(.rv-listing) #rv-cs, body:not(.rv-listing) #rv-md { margin-left: 400px; } #rv-md .mv-sheet, #rv-md .fs { left: 400px; } body:not(.rv-listing) #rv-om { left: 400px; }
  }
</style>
''' + mr_html.strip() + '''
<div class="rv-tabs"><button data-tab="fd" aria-pressed="true">Findings</button><button data-tab="md" aria-pressed="false">Model</button><button data-tab="cs" aria-pressed="false">Entry points</button><button data-tab="om" aria-pressed="false">Map</button></div>
<div id="rv-fd">''' + fd_html.strip() + '''</div>
<div id="rv-md" class="off">''' + md_html.strip() + '''</div>
<div id="rv-cs" class="off">''' + cs_html.strip() + '''</div>
<div id="rv-om" class="off">''' + pm_html.strip() + '''</div>
<script>
// Bridge between the parts: tabs, starting every tab on a graph, and the hand-overs between them.
var RV = (function () {
  var RV = {}, at = {}, shown = 'fd', first = true, hasModel = false, params = new URLSearchParams(location.search);
  var panes = { fd: document.getElementById('rv-fd'), md: document.getElementById('rv-md'), cs: document.getElementById('rv-cs'), om: document.getElementById('rv-om') };
  // On a wide screen the first pane is always there, so it is never the tab shown: the model is,
  // else the map. The Model tab goes with the model.
  var wide = window.matchMedia('(min-width: 1100px)');
  function settle() {
    if (shown === 'md' && !hasModel) RV.tab('fd');
    if (wide.matches && shown === 'fd') RV.tab(hasModel ? 'md' : 'om');
  }
  if (wide.addEventListener) wide.addEventListener('change', settle);
  document.body.classList.add('rv-listing');
  RV.tab = function (name) {
    if (name === shown) return;
    at[shown] = window.scrollY; shown = name;
    Object.keys(panes).forEach(function (k) { panes[k].className = k === name ? '' : 'off'; });
    [].forEach.call(document.querySelectorAll('.rv-tabs button'), function (b) { b.setAttribute('aria-pressed', b.dataset.tab === name); });
    if (name === 'om' && RV.mapShown) RV.mapShown(); else window.scrollTo(0, at[name] || 0);
    if (name === 'md') RV.modelsShown();
  };
  document.querySelector('.rv-tabs').addEventListener('click', function (e) { if (e.target.dataset.tab) RV.tab(e.target.dataset.tab); });
  window.addEventListener('resize', function () { if (RV.omResize) RV.omResize(); if (RV.modelsShown) RV.modelsShown(); });
  // Starts every tab on one graph file's text and its map layout (or null); the tab shown stays.
  // The models belong to no project: they are drawn from the whole graph.
  RV.show = function (text, layout, wholeGraph) {
    at = {}; window.scrollTo(0, 0);
    var g = JSON.parse(text), l = null; try { l = layout ? JSON.parse(layout) : null; } catch (e) { l = null; }
    RV.startFindings(g); RV.startMap(g, l, text);
    RV.startCs(JSON.parse(text));  // the call-stack part adds to the objects it reads: its own copy
    hasModel = RV.hasModel(wholeGraph); document.body.classList.toggle('rv-model', hasModel); RV.startModels(wholeGraph);
    settle();
  };
  RV.loaded = function () {
    if (!first) return; first = false;
    setTimeout(function () { if (params.get('trace')) RV.showStackOnMap(params.get('trace') === '1' ? null : 'cls:' + params.get('trace')); else if (params.get('tab')) RV.tab(params.get('tab')); }, 0);
  };
  return RV;
})();
</script>
<script>
''' + fd_js + '''</script>
<script>
''' + pan_and_zoom_js + model_words_js + part_box_js + boxes_and_lines_js + what_holds_a_guard_js + state_findings_js + links_between_parts_js + shown_link_kinds_js + variable_parts_js + full_state_layout_js + lines_through_lanes_js + http_contract_rows_js + http_contract_layout_js + model_rules_rows_js + model_rules_layout_js + md_js + vp_js + fs_js + hc_js + ru_js +'''</script>
<script>
''' + cs_js + '''</script>
<script>
''' + pm_js + '''</script>
<script>
''' + st_js + '''</script>
<script>
''' + hp_js + '''</script>
<script>
''' + split_js + mr_js + '''</script>
'''
# Always LF line endings, whatever the platform's default.
open(M + 'review-app.html', 'w', encoding='utf-8', newline=NL).write(page)
print('ok', len(page))

# ---------------- the layout worker ----------------
# placed-layout.mjs as a plain script: without its imports (ELK and moduleLabel are already there)
# and without `export`.
elk_dir = M + 'node_modules/elkjs/'
if not os.path.isfile(elk_dir + 'lib/elk.bundled.js'):
    print('note: elkjs is not installed (npm install in mockups): layout-worker.js is left as it is')
    raise SystemExit(0)
import json
elk_version = json.load(open(elk_dir + 'package.json', encoding='utf-8'))['version']
layout_js = sub(layout_js, [("import ELK from 'elkjs';" + NL, ''), ("import { moduleLabel } from './graph-split.js';" + NL, '')])
layout_js = re.sub(r'^export (const|async function) ', r'\1 ', layout_js, flags=re.M)
model_layout_js = sub(model_layout_js, [("import ELK from 'elkjs';" + NL, '')])
model_layout_js = re.sub(r'^export (const|async function) ', r'\1 ', model_layout_js, flags=re.M)
assert not re.search(r'^\s*(import|export)\b', layout_js + model_layout_js, re.M)
worker = '''/* The layout worker of the review page, written by mockups/build-review-app.py: do not edit.
 *
 * It holds elkjs ''' + elk_version + ''' unchanged (lib/elk.bundled.js), Copyright (c) 2017, 2021 Kiel
 * University and others, made available under the terms of the Eclipse Public License 2.0, which is
 * available at http://www.eclipse.org/legal/epl-2.0 (SPDX-License-Identifier: EPL-2.0); its
 * source is at https://github.com/kieler/elkjs. Then mockups/graph-split.js,
 * mockups/placed-layout.mjs and mockups/model-layout.mjs, and the few lines that answer the page.
 */
(function () {
// elkjs takes over self.onmessage when it sees no document, as if it were its own worker; a
// document of its own keeps it a library called from here.
var document = {};
''' + read('node_modules/elkjs/lib/elk.bundled.js') + '''
}).call(self);
''' + split_js + layout_js + '''
// The model layout keeps its names to itself: the map's layout has some of the same.
var placeModels = (function () {
''' + model_layout_js + '''
return placeModels;
})();

// The page sends { id, graph: the text of the graph to lay out, drawing: 'map' or 'models' } and gets { id, layout } back, or
// { id, error } when the layout fails.
self.onmessage = function (e) {
  var q = e.data;
  Promise.resolve().then(function () { return q.drawing === 'models' ? placeModels(JSON.parse(q.graph)) : placeGraph(JSON.parse(q.graph)); }).then(
    function (layout) { self.postMessage({ id: q.id, layout: layout }); },
    function (err) { self.postMessage({ id: q.id, error: String(err && err.message || err) }); });
};
'''
open(M + 'layout-worker.js', 'w', encoding='utf-8', newline=NL).write(worker)
print('ok layout-worker.js', len(worker))
