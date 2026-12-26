// One project of a graph that holds several (docs/graph-format.md, "Projects"): its classes, the
// packages above them, the libraries they use, the links between them, and the findings and
// overlaps that concern them. What belongs to no project (the functional model, a finding about
// none of the code) stays in each. Links to another project, such as a front end's requests to the back
// end, are left out. Used by the review page and its layout worker (both written by
// build-review-app.py), so that a map is laid out for exactly what the page shows.
function splitGraph(g, id) {
  var keep = {}, by = {}, anyUse = false;
  g.nodes.forEach(function (n) { by[n.id] = n; });
  g.nodes.forEach(function (n) {
    if (n.kind !== 'class' || n.project !== id) return;
    keep[n.id] = 1;
    for (var p = by[n.parent]; p && !keep[p.id]; p = by[p.parent]) keep[p.id] = 1;
  });
  // The common top of a graph with several languages belongs to no project.
  var top = by['pkg:'] && !by['pkg:'].lang && !g.nodes.some(function (n) { return n.kind === 'class' && keep[n.id] && n.parent === 'pkg:'; }) ? 'pkg:' : null;
  if (top) delete keep[top];
  g.links.forEach(function (l) { if (l.kind === 'uses') { anyUse = true; if (keep[l.from] && by[l.to] && by[l.to].kind === 'library') keep[l.to] = 2; } });
  function stays(n) { return n.kind === 'class' || n.kind === 'package' ? keep[n.id] : n.kind === 'library' ? keep[n.id] || !anyUse : true; }
  var nodes = g.nodes.filter(stays).map(function (n) {
    if (top && n.parent === top) { var c = {}; for (var k in n) c[k] = n[k]; c.parent = null; return c; }
    return n;
  });
  var has = {}; nodes.forEach(function (n) { has[n.id] = 1; });
  function cls(spot) { return spot ? spot['class'] || (spot.path && spot.path.length ? spot.path[0].split('#')[0] : null) : null; }
  var out = {};
  for (var k in g) out[k] = g[k];
  out.nodes = nodes;
  out.links = g.links.filter(function (l) { return has[l.from] && has[l.to]; });
  out.findings = g.findings && g.findings.filter(function (f) {
    var main = cls(f);
    if (main) return !!has[main];
    var places = (f.evidence || []).map(cls).filter(Boolean);
    return !places.length || places.some(function (c) { return has[c]; });
  });
  out.overlaps = (g.overlaps || []).filter(function (o) { return o.libraries.filter(function (l) { return has[l] || has['lib:' + l]; }).length > 1; });
  out.projects = (g.projects || []).filter(function (p) { return p.id === id; });
  return out;
}
// The name of a module (graph format, "Modules"): its package's name, with the names of the
// packages above it up to the one right below the root when it is a part of a module that was
// split (`extract::rust`). `by` maps ids to nodes.
function moduleLabel(by, id) {
  var p = by[id]; if (!p) return id;
  var names = [p.name], sep = p.lang === 'rust' ? '::' : '.';
  for (var q = by[p.parent]; q && q.parent && by[q.parent] && by[q.parent].lang; q = by[q.parent]) names.unshift(q.name);
  return names.join(sep);
}
export { splitGraph, moduleLabel };
