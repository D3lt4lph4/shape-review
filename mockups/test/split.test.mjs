// One project of a graph that holds several: node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { splitGraph } from '../graph-split.js';

const cls = (id, parent, project, extra = {}) => ({ id: 'cls:' + id, kind: 'class', name: id.split('.').pop(), parent: 'pkg:' + parent, project, status: 'unchanged', ...extra });
const pkg = (id, parent, lang) => ({ id: 'pkg:' + id, kind: 'package', name: id || '(root)', parent: parent == null ? null : 'pkg:' + parent, lang, status: 'unchanged' });
const graph = {
  version: 4, repo: 'demo', base: null, head: { ref: 'main', commit: 'abc' },
  projects: [{ id: 'backend', path: 'backend', lang: 'java', classes: 2 }, { id: 'frontend', path: 'frontend', lang: 'typescript', classes: 1 }],
  nodes: [
    pkg('', null), pkg('com.app', '', 'java'), pkg('com.app.web', 'com.app', 'java'), pkg('frontend', '', 'typescript'), pkg('frontend.views', 'frontend', 'typescript'),
    cls('com.app.web.Api', 'com.app.web', 'backend'), cls('com.app.App', 'com.app', 'backend'), cls('frontend.views.Home', 'frontend.views', 'frontend'),
    { id: 'lib:org:spring', kind: 'library', name: 'spring', status: 'unchanged' }, { id: 'lib:npm:vue', kind: 'library', name: 'vue', status: 'unchanged' },
  ],
  links: [
    { from: 'cls:com.app.App', to: 'cls:com.app.web.Api', kind: 'depends', status: 'unchanged' },
    { from: 'cls:frontend.views.Home', to: 'cls:com.app.web.Api', kind: 'depends', relations: ['requests'], status: 'unchanged' },
    { from: 'cls:com.app.web.Api', to: 'lib:org:spring', kind: 'uses', status: 'unchanged' },
    { from: 'cls:frontend.views.Home', to: 'lib:npm:vue', kind: 'uses', status: 'unchanged' },
  ],
  overlaps: [],
  findings: [
    { kind: 'loopCall', text: 'back', class: 'cls:com.app.web.Api' },
    { kind: 'loopCall', text: 'front', path: ['cls:frontend.views.Home#load', 'cls:com.app.web.Api#list'] },
  ],
};

test('a project keeps its classes, their packages, its libraries and its own links', () => {
  const back = splitGraph(graph, 'backend'), ids = back.nodes.map((n) => n.id);
  assert.deepEqual(ids, ['pkg:com.app', 'pkg:com.app.web', 'cls:com.app.web.Api', 'cls:com.app.App', 'lib:org:spring']);
  assert.equal(back.nodes[0].parent, null, 'the common top is gone, so the language root is the root');
  assert.deepEqual(back.links.map((l) => l.to), ['cls:com.app.web.Api', 'lib:org:spring']);
  assert.deepEqual(back.findings.map((f) => f.text), ['back']);
  assert.deepEqual(back.projects.map((p) => p.id), ['backend']);
});

test('a link to another project is left out, and the whole graph is untouched', () => {
  const front = splitGraph(graph, 'frontend');
  assert.deepEqual(front.nodes.map((n) => n.id), ['pkg:frontend', 'pkg:frontend.views', 'cls:frontend.views.Home', 'lib:npm:vue']);
  assert.deepEqual(front.links.map((l) => l.kind), ['uses']);
  assert.deepEqual(front.findings.map((f) => f.text), ['front']);
  assert.equal(graph.nodes.length, 10); assert.equal(graph.nodes[1].parent, 'pkg:');
});
