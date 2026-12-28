// The references and the matches between parts: node --test "mockups/test/*.test.mjs"
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LinkKind, matchesAmong, matchesOfField, linksBetweenParts } from '../links-between-parts.js';

const matchOf = (one, other, stateFunction, variable = 'shop') => ({ ends: [one, other].map((name) => { const [part, field] = name.split('.'); return { variable, part, field }; }), comparisons: [{ stateFunction }, { stateFunction: 'comparesLater' }] });
const nodesById = {
  Order: { fields: [{ name: 'customerKey', references: [{ part: 'Customer', field: 'key', optional: true, invariant: 'customersExist' }] }, { name: 'town' }] },
  Customer: { fields: [{ name: 'key' }, { name: 'town' }] }, Depot: { fields: [{ name: 'town' }] },
};
const allPartIds = new Set(Object.keys(nodesById));

test('a match of two drawn parts names both fields and rests on its first state function', () => {
  const links = linksBetweenParts(allPartIds, nodesById, [matchOf('Order.town', 'Depot.town', 'NearestDepot')]);
  assert.deepEqual(links.filter((link) => link.kind === LinkKind.Match), [{ id: 'Order.town ~ Depot.town', kind: LinkKind.Match, holder: 'Order', target: 'Depot', label: 'town ~ town', saidBy: 'NearestDepot' }]);
});

test('a reference rests on its invariant', () => {
  const [reference] = linksBetweenParts(allPartIds, nodesById, []);
  assert.deepEqual([reference.kind, reference.label, reference.saidBy], [LinkKind.Reference, 'customerKey 0..1', 'customersExist']);
});

test('the matches lead to the part that most of them have', () => {
  const links = linksBetweenParts(allPartIds, nodesById, [matchOf('Depot.town', 'Order.town', 'one'), matchOf('Customer.town', 'Depot.town', 'other')]);
  assert.deepEqual(links.filter((link) => link.kind === LinkKind.Match).map((link) => link.target), ['Depot', 'Depot']);
});

test('a match with a part that is not drawn is left out', () => {
  assert.deepEqual(matchesAmong([matchOf('Order.town', 'Depot.town', 'NearestDepot')], new Set(['Order'])), []);
});

test('two fields matched under two variables are one match', () => {
  assert.equal(matchesAmong([matchOf('Order.town', 'Depot.town', 'one', 'shop'), matchOf('Order.town', 'Depot.town', 'one', 'archive')], allPartIds).length, 1);
});

test('each of the two fields says the other', () => {
  const matches = [matchOf('Order.town', 'Depot.town', 'NearestDepot')];
  assert.equal(matchesOfField(matches, 'Order', 'town')[0].end.part, 'Depot'); assert.equal(matchesOfField(matches, 'Depot', 'town')[0].end.part, 'Order');
});

test('a field that nothing compares has no match', () => {
  assert.deepEqual(matchesOfField([matchOf('Order.town', 'Depot.town', 'NearestDepot')], 'Order', 'customerKey'), []);
});
