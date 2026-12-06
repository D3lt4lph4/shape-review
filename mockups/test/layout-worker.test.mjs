// The layout worker the page lays out its maps with (layout-worker.js, written by
// build-review-app.py) gives the same layout as placed-layout.mjs in Node: node --test mockups/test/
// The worker's file is run as it is, in a context of its own that stands for the worker's global
// scope, and is sent what the page sends it: the text of the graph shown (one project of it when
// the graph holds several, as build-layouts.mjs lays them out).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs'; import path from 'node:path'; import vm from 'node:vm'; import { fileURLToPath } from 'node:url';
import { placeGraph, LAYOUT_VERSION } from '../placed-layout.mjs';
import { splitGraph } from '../graph-split.js';

const here = path.dirname(fileURLToPath(import.meta.url)), root = path.join(here, '..', '..');
const read = (file) => JSON.parse(fs.readFileSync(path.join(root, file), 'utf8'));

// The worker, loaded once: ask(text) answers as it answers the page.
const worker = (() => {
  const waiting = new Map();
  const scope = { setTimeout, clearTimeout, console };
  scope.self = scope;
  scope.postMessage = (m) => { waiting.get(m.id)(m); waiting.delete(m.id); };
  vm.createContext(scope);
  vm.runInContext(fs.readFileSync(path.join(here, '..', 'layout-worker.js'), 'utf8'), scope, { filename: 'layout-worker.js' });
  let id = 0;
  return { scope, ask: (text) => new Promise((done) => { waiting.set(++id, done); scope.onmessage({ data: { id, graph: text } }); }) };
})();

// The layout of each part shown of `g`, from the worker and from Node, as JSON.
async function same(g) {
  const ids = (g.projects || []).map((p) => p.id), parts = ids.length > 1 ? ids.map((id) => splitGraph(g, id)) : [g];
  for (const part of parts) {
    const got = await worker.ask(JSON.stringify(part));
    assert.equal(got.error, undefined);
    const expected = JSON.stringify(await placeGraph(part));
    assert.equal(JSON.stringify(got.layout), expected, 'the worker lays out ' + ((part.projects || [])[0] || {}).id + ' as Node does');
  }
  return parts.length;
}

test('the worker is made of the same layout code', () => {
  const text = fs.readFileSync(path.join(here, '..', 'layout-worker.js'), 'utf8');
  assert.match(text.slice(0, 1000), /Eclipse Public License 2\.0/);
  assert.equal(vm.runInContext('LAYOUT_VERSION', worker.scope), LAYOUT_VERSION);
  const page = fs.readFileSync(path.join(here, '..', 'review-app.html'), 'utf8');
  assert.ok(page.includes('var LAYOUT_VERSION = ' + LAYOUT_VERSION + ';'), 'the page keeps layouts under the same version');
});

test('a graph is laid out by the worker as by Node', async () => {
  assert.equal(await same(read('viewer/test/fixtures/sample-v3.json')), 1);
});

test('each project of a graph that holds several is laid out by the worker as by Node', async () => {
  // The fixture's classes shared out between two projects.
  const g = read('viewer/test/fixtures/sample-v3.json'), classes = g.nodes.filter((n) => n.kind === 'class');
  classes.forEach((c, i) => { c.project = i % 2 ? 'b' : 'a'; });
  g.projects = [{ id: 'a', classes: Math.ceil(classes.length / 2) }, { id: 'b', classes: Math.floor(classes.length / 2) }];
  assert.equal(await same(g), 2);
});

test('an error in the layout is answered, not thrown', async () => {
  const got = await worker.ask('{"nodes":');
  assert.equal(typeof got.error, 'string');
  assert.equal(got.layout, undefined);
});

// Larger graphs of real repositories, where this computer has them (viewer/data is not in git).
for (const file of ['viewer/data/btlr/project.json', 'viewer/data/shape.json', 'viewer/data/btlr.json']) {
  const there = fs.existsSync(path.join(root, file));
  test('the worker lays out ' + file + ' as Node does', { skip: there ? false : 'not on this computer' }, async () => {
    assert.ok(await same(read(file)) >= 1);
  });
}
