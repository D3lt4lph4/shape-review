// The drawing of the functional models: where each element stands, and the same from the worker as
// from Node. node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs'; import path from 'node:path'; import vm from 'node:vm'; import { fileURLToPath } from 'node:url';
import { placeModels } from '../model-layout.mjs';
import { splitGraph } from '../graph-split.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const modelGraph = JSON.parse(fs.readFileSync(path.join(here, 'fixtures', 'functional-model.json'), 'utf8'));
const TILL = 'model:till';

test('the elements stand in four columns: actions, variables, state functions, invariants', async () => {
  const [till] = (await placeModels(modelGraph)).models;
  assert.deepEqual(till.columns.map((column) => column.kind), ['action', 'variable', 'stateFunction', 'invariant']);
  const columnOf = Object.fromEntries(till.columns.map((column) => [column.kind, column.x]));
  assert.deepEqual([...till.columns].sort((left, right) => left.x - right.x), till.columns, 'the columns go from left to right');
  modelGraph.nodes.filter((node) => node.models?.[0] === TILL && !['assumption', 'part'].includes(node.kind)).forEach((node) => {
    assert.equal(till.elements[node.id].x, columnOf[node.kind], node.id + ' is in the column of its kind');
  });
});

test('every link of the drawing goes from the side of one element to the side of the other', async () => {
  const [till] = (await placeModels(modelGraph)).models;
  const drawnLinkCount = modelGraph.links.filter((link) => link.kind !== 'keptBy' && link.from in till.elements && link.to in till.elements).length;
  assert.equal(till.links.length, drawnLinkCount);
  till.links.forEach((link) => {
    const [left, right] = link.kind === 'changes' ? [till.elements[link.from], till.elements[link.to]] : [till.elements[link.to], till.elements[link.from]];
    assert.deepEqual(link.points[0], [left.x + left.w, left.y + left.h / 2]);
    assert.deepEqual(link.points.at(-1), [right.x, right.y + right.h / 2]);
  });
});

test('the actions and the variables start at the top', async () => {
  const [till] = (await placeModels(modelGraph)).models;
  const topOf = (kind) => Math.min(...modelGraph.nodes.filter((node) => node.models?.[0] === TILL && node.kind === kind).map((node) => till.elements[node.id].y));
  assert.equal(topOf('action'), topOf('variable'));
});

test('no element covers another', async () => {
  const [till] = (await placeModels(modelGraph)).models, places = Object.values(till.elements);
  places.forEach((place, index) => places.slice(index + 1).forEach((other) => {
    assert.ok(place.x + place.w <= other.x || other.x + other.w <= place.x || place.y + place.h <= other.y || other.y + other.h <= place.y);
  }));
});

test('what keeps an invariant is left out of the drawing', async () => {
  const [till] = (await placeModels(modelGraph)).models;
  assert.deepEqual([...new Set(till.links.map((link) => link.kind))].sort(), ['builtFrom', 'changes', 'reads']);
});

test('only what a state function reads is drawn, not what an action or an invariant reads', async () => {
  const [till] = (await placeModels(modelGraph)).models;
  const readLink = modelGraph.links.find((link) => link.kind === 'reads'), action = modelGraph.links.find((link) => link.kind === 'changes').from;
  const invariant = modelGraph.links.find((link) => link.kind === 'builtFrom').from;
  const links = [...modelGraph.links, { ...readLink, from: action }, { ...readLink, from: invariant }];
  const [tillWithReads] = (await placeModels({ ...modelGraph, links })).models;
  assert.deepEqual(tillWithReads, till);
});

test('an element that two models share stands in the first of them only', async () => {
  const shared = modelGraph.nodes.find((node) => node.kind === 'stateFunction' && node.models[0] === TILL);
  const nodes = modelGraph.nodes.map((node) => (node === shared ? { ...node, models: [TILL, 'model:display'] } : node));
  const [till, display] = (await placeModels({ ...modelGraph, nodes })).models;
  assert.ok(shared.id in till.elements);
  assert.ok(!(shared.id in display.elements));
});

test('each model has a drawing of its own', async () => {
  const layout = await placeModels(modelGraph);
  assert.deepEqual(layout.models.map((model) => model.id), [TILL, 'model:display']);
  assert.ok(!Object.keys(layout.models[1].elements).some((id) => id in layout.models[0].elements));
});

test('a graph without a model has no drawing', async () => {
  assert.deepEqual(await placeModels({ nodes: [], links: [] }), { models: [] });
});

test('the worker draws the models as Node does', async () => {
  const answers = [], scope = { setTimeout, clearTimeout, console, postMessage: (answer) => answers.push(answer) };
  scope.self = scope; vm.createContext(scope);
  vm.runInContext(fs.readFileSync(path.join(here, '..', 'layout-worker.js'), 'utf8'), scope, { filename: 'layout-worker.js' });
  scope.onmessage({ data: { id: 1, drawing: 'models', graph: JSON.stringify(modelGraph) } });
  while (!answers.length) await new Promise((wait) => setTimeout(wait, 10));
  assert.equal(answers[0].error, undefined);
  assert.equal(JSON.stringify(answers[0].layout), JSON.stringify(await placeModels(modelGraph)));
});

test('the models, which belong to no project, stay whole in each project', () => {
  const graph = { ...modelGraph, projects: [{ id: 'a' }, { id: 'b' }] };
  const modelNodeIds = (nodes) => nodes.filter((node) => node.kind === 'model' || node.models).map((node) => node.id);
  assert.deepEqual(modelNodeIds(splitGraph(graph, 'a').nodes), modelNodeIds(modelGraph.nodes));
  assert.equal(splitGraph(graph, 'b').links.filter((link) => link.kind === 'changes').length, modelGraph.links.filter((link) => link.kind === 'changes').length);
});

test('a finding about none of the code stays in each project', () => {
  const graph = { ...modelGraph, projects: [{ id: 'a' }, { id: 'b' }], findings: [{ kind: 'modelRefused', text: 'refused', evidence: [{ text: 'why' }] }] };
  assert.equal(splitGraph(graph, 'a').findings.length, 1);
});
