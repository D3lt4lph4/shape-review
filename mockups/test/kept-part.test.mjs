// A variable that keeps one part, drawn with it as one box: which do, what the box says, and what the built page draws
// and says of it: node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { boxOfKeptPart, keptPartOf } from '../kept-part.js';
import { startReviewPage } from './review-page.mjs';

const PHONE = { width: 352, height: 44 };
const shop = JSON.parse(fs.readFileSync(new URL('fixtures/references-across-variables.json', import.meta.url), 'utf8'));
const ORDERS = 'variable:Shop/orders', ORDER = 'part:Shop/Order';
const byId = (...nodes) => Object.fromEntries(nodes.map((node) => [node.id, node]));
const held = (part, multiplicity = 'one') => ({ part, multiplicity });
const variable = (name, ...heldParts) => ({ id: name, kind: 'variable', name, status: 'unchanged', cover: 'checked', heldParts });
const part = (name, more) => ({ id: name, kind: 'part', name, status: 'unchanged', cover: 'checked', fields: [], ...more });

// ---- which are one box ----

test('the box is named after the part, has the id of the variable, and says how many are kept unless it is one', () => {
  const keptAs = (multiplicity) => boxOfKeptPart(variable('runs', held('Run', multiplicity)), byId(part('Run'))).keptAs;
  assert.deepEqual(['one', 'optional', 'many'].map(keptAs), ['kept as runs', 'kept as runs, one or none', 'kept as runs, many']);
  const { id, name } = boxOfKeptPart(variable('runs', held('Run')), byId(part('Run')));
  assert.deepEqual([id, name], ['runs', 'Run']);
});

test('a variable that holds no part or several has a box of its own', () => {
  assert.equal(boxOfKeptPart(variable('isOpen'), {}), null);
  assert.equal(boxOfKeptPart({ id: 'isOpen', kind: 'variable', name: 'isOpen' }, {}), null);
  assert.equal(boxOfKeptPart(variable('floor', held('Line'), held('Check')), byId(part('Line'), part('Check'))), null);
});

test('the box says both covers where they differ, and is changed where only one of the two is', () => {
  const box = boxOfKeptPart(variable('runs', held('Run')), byId(part('Run', { cover: 'declared', status: 'added' })));
  assert.deepEqual([box.cover, box.status], ['checked, declared', 'changed']);
});

test('the part leads to the variable that keeps it, a part of another part to none', () => {
  const nodesById = byId(variable('runs', held('Run')), part('Run'), part('End'), { id: 'Start', kind: 'action' });
  assert.equal(keptPartOf(nodesById.Run, nodesById).variable.id, 'runs');
  assert.equal(keptPartOf(nodesById.End, nodesById), null); assert.equal(keptPartOf(nodesById.Start, nodesById), null);
});

// ---- the page ----

function openState(graph) { const page = startReviewPage(graph, PHONE); page.openTab('State'); return page; }
function openAll(graph) { const page = openState(graph); page.bar.all('button').find((button) => button.dataset.mode === 'full').onclick(); return page; }
const boxIn = (host, id) => host.querySelectorAll('[data-element]').find((box) => box.dataset.element === id);
const textsOf = (elements) => elements.map((element) => element.textContent);

test('one box for each variable, with the name of the part it keeps', () => {
  assert.deepEqual(textsOf(openState(shop).variables.children), ['Orderkept as orders, many', 'Cataloguekept as catalogue', 'Customerkept as customers, many', 'isOpen']);
});

test('a variable of several parts keeps its name, with each part and how many', () => {
  const graph = { ...shop, nodes: shop.nodes.map((node) => (node.id === ORDERS ? { ...node, heldParts: [held(ORDER, 'many'), held('part:Shop/Customer')] } : node)) };
  assert.equal(boxIn(openState(graph).variables, ORDERS).textContent, 'ordersOrdermanyCustomerone');
});

test('the box opens into the fields of its part, then the parts under it', () => {
  const page = openState(shop); boxIn(page.variables, ORDERS).onclick();
  const [first, ...others] = page.openedVariable.querySelectorAll('.vp-box');
  assert.match(first.textContent, /^Orderkept as orders, manytestednumber : Nat/); assert.ok(first.classNames.includes('vp-variable'));
  assert.deepEqual(others.map((box) => box.querySelector('.vp-name').textContent), ['OrderLine', 'Address']);
});

test('all in one picture has one box for a variable and its part', () => {
  const page = openAll(shop), names = textsOf(page.full.querySelectorAll('.vp-name'));
  assert.equal(names.filter((name) => name === 'Order').length, 1); assert.ok(!names.includes('orders')); assert.ok(names.includes('isOpen'));
});

/** A press of a key on something of the picture, which the page takes as a tap. */
const tapInPicture = (page, target) => page.full.querySelector('.fs').listeners.click({ detail: 0, target });

test('a tap on the box opens the fields of its part in place, and one on the fields its sheet', () => {
  const page = openAll(shop), box = boxIn(page.full, ORDERS);
  tapInPicture(page, box.querySelector('.vp-heading')); assert.match(box.querySelector('.vp-fields').textContent, /^number : Nat/); assert.equal(page.sheet.hidden, true);
  tapInPicture(page, box.querySelector('.vp-fields')); assert.match(page.sheet.textContent, /^×Orderkept as orders/); assert.ok(box.classNames.includes('selected'));
  tapInPicture(page, box.querySelector('.vp-heading')); assert.equal(box.querySelector('.vp-fields'), null);
});

test('the arrows between parts still have both their ends', () => {
  const linkNames = textsOf(openAll(shop).full.querySelectorAll('.fs-link'));
  assert.ok(linkNames.includes('customerKey 0..1'), linkNames.join());
});

test('a second variable that keeps the same part has a box that leads to its own sheet', () => {
  const pastOrders = { ...shop.nodes.find((node) => node.id === ORDERS), id: 'variable:Shop/pastOrders', name: 'pastOrders' };
  const page = openAll({ ...shop, nodes: [...shop.nodes, pastOrders] }), boxes = page.full.querySelectorAll('.fs-box').filter((box) => /^Order( ↑)?kept/.test(box.textContent));
  assert.deepEqual(textsOf(boxes), ['Orderkept as orders, manytested', 'Order ↑kept as pastOrders, many']);
  page.select(pastOrders.id); assert.match(page.sheet.textContent, /^×Orderkept as pastOrders, many/);
});

test('the sheet has the sentences of both, the fields, and each thing once', () => {
  const place = (line) => ({ file: 'model/tla/Shop.tla', line }), code = (reference) => ({ reference, match: 'text' });
  const additions = { [ORDERS]: { place: place(3), code: [code('src/orders.rs'), code('src/order.rs')] }, [ORDER]: { place: place(9), code: [code('src/order.rs')] } };
  const page = startReviewPage({ ...shop, nodes: shop.nodes.map((node) => ({ ...node, ...additions[node.id] })) });
  page.select(ORDERS);
  assert.match(page.sheet.textContent, /^×Orderkept as orders, many · testeda Rust test checks it against the codeEvery order taken\.One order\.number : Nat.*Codesrc\/orders\.rssrc\/order\.rsTLA\+model\/tla\/Shop\.tla:3model\/tla\/Shop\.tla:9$/);
});

test('the sheet says which of the two each cover is of, where they differ', () => {
  const page = startReviewPage(shop); page.select('variable:Shop/catalogue');
  assert.match(page.sheet.textContent, /catalogue: TLC tries to break it.*Catalogue: only written down/);
});

test('the sheet is the same from the part, and the one box is marked for either', () => {
  const page = startReviewPage(shop, PHONE);
  page.select(ORDERS); const saidOfVariable = page.sheet.textContent;
  assert.ok(boxIn(page.variables, ORDERS).classNames.includes('selected'));
  page.select(ORDER); assert.equal(page.sheet.textContent, saidOfVariable);
  assert.ok(boxIn(page.openedVariable, ORDERS).classNames.includes('selected'));
  boxIn(page.openedVariable, ORDERS).onclick(); assert.equal(page.sheet.hidden, true);
});

test('a rule keeps naming the variable it reads', () => {
  const rule = shop.nodes.find((node) => node.kind === 'invariant');
  const page = startReviewPage({ ...shop, links: [...(shop.links || []), { from: rule.id, to: ORDERS, kind: 'reads', status: 'unchanged' }] }, PHONE); page.openTab('Rules');
  assert.deepEqual(textsOf(page.rules.querySelectorAll('.ru-read')), ['orders']);
});
