// Which part hangs under which when a variable is opened: node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { partsUnderVariable, lanesOfLinks, setInSigns } from '../variable-parts.js';

const part = (id, ...fields) => ({ id, kind: 'part', fields: fields.map((heldParts, index) => ({ name: 'field' + index, set: 'Set', heldParts })) });
const held = (partId, multiplicity = 'one') => ({ part: partId, multiplicity });
const variable = (...heldParts) => ({ id: 'floor', kind: 'variable', heldParts });
const byId = (...parts) => Object.fromEntries(parts.map((node) => [node.id, node]));
/** Each part with those under it, as [id, multiplicities, ...parts under it]. */
const outline = (heldParts) => heldParts.map((place) => [place.part.id + (place.isDrawnAbove ? ' above' : ''), place.multiplicities.join(), ...outline(place.partsUnder)]);

test('each part hangs under the part whose field holds it', () => {
  const nodesById = byId(part('Floor', [held('Line', 'many')], undefined, [held('Client', 'many')]), part('Line', [held('Storage', 'optional')]), part('Storage'), part('Client'));
  assert.deepEqual(outline(partsUnderVariable(variable(held('Floor', 'optional')), nodesById)),
    [['Floor', 'optional', ['Line', 'many', ['Storage', 'optional']], ['Client', 'many']]]);
});

test('a part that two parts hold is drawn under the first of them only', () => {
  const nodesById = byId(part('Floor', [held('Line')], [held('Step')]), part('Line', [held('Step', 'many')]), part('Step', [held('Label')]), part('Label'));
  assert.deepEqual(outline(partsUnderVariable(variable(held('Floor')), nodesById)),
    [['Floor', 'one', ['Line', 'one', ['Step', 'many', ['Label', 'one']]], ['Step above', 'one']]]);
});

test('a part that two fields of one part hold is linked once with what each says', () => {
  const nodesById = byId(part('Line', [held('Step')], [held('Step', 'many')]), part('Step'));
  assert.deepEqual(outline(partsUnderVariable(variable(held('Line')), nodesById)), [['Line', 'one', ['Step', 'one,many']]]);
});

test('a part that holds itself does not hang under itself without end', () => {
  const nodesById = byId(part('Group', [held('Group', 'many')]));
  assert.deepEqual(outline(partsUnderVariable(variable(held('Group')), nodesById)), [['Group', 'one', ['Group above', 'many']]]);
});

test('a part that two variables hold is drawn under the first of them when they are drawn together', () => {
  const nodesById = byId(part('Address')), drawnPartIds = new Set();
  partsUnderVariable(variable(held('Address')), nodesById, drawnPartIds);
  assert.deepEqual(outline(partsUnderVariable(variable(held('Address')), nodesById, drawnPartIds)), [['Address above', 'one']]);
});

test('a variable that no set gives a part has nothing under it', () => {
  assert.deepEqual(partsUnderVariable({ id: 'ore', kind: 'variable' }, {}), []);
});

const referring = (id, fieldsHeld, ...targetIds) => { const holder = part(id, ...fieldsHeld); holder.fields.push(...targetIds.map((target) => ({ name: 'to' + target, set: 'Texts', references: [{ part: target, field: 'key', invariant: 'invariant' }] }))); return holder; };
const lanes = (...parts) => Object.fromEntries(lanesOfLinks(partsUnderVariable(variable(held(parts[0].id)), byId(...parts)), []));

test('the references to one part share a lane, the shortest run beside the boxes', () => {
  assert.deepEqual(lanes(referring('Floor', [[held('Factory')], [held('Line')], [held('Check')]]), part('Factory'), referring('Line', [], 'Factory', 'Line'), referring('Check', [], 'Factory')), { Line: 0, Factory: 1 });
});

test('two references that run beside different boxes take the same lane', () => {
  assert.deepEqual(lanes(referring('Floor', [[held('Line')], [held('Check')]]), referring('Line', [], 'Line'), referring('Check', [], 'Check')), { Line: 0, Check: 0 });
});

test('a reference to a part of another variable has no lane', () => {
  assert.deepEqual(lanes(referring('Floor', [], 'WorkItem'), part('WorkItem')), {});
});

const matching = (...partAndFieldNames) => ({ ends: partAndFieldNames.map((name) => { const [partName, field] = name.split('.'); return { variable: 'shop', part: partName, field }; }), comparisons: [{ stateFunction: 'compares' }] });
const withFields = (id, heldParts, ...fieldNames) => { const owner = part(id, heldParts); owner.fields.push(...fieldNames.map((name) => ({ name, set: 'Texts' }))); return owner; };

test('two fields that match each other have a lane for their line', () => {
  const floor = withFields('Floor', [held('Line')], 'firstLabel'), line = withFields('Line', [], 'label');
  assert.deepEqual(Array.from(lanesOfLinks(partsUnderVariable(variable(held('Floor')), byId(floor, line)), [matching('Floor.firstLabel', 'Line.label')]).values()), [0]);
});

test('a match with a part of another variable has no lane', () => {
  const floor = withFields('Floor', [], 'firstLabel'), workItem = withFields('WorkItem', [], 'label');
  assert.equal(lanesOfLinks(partsUnderVariable(variable(held('Floor')), byId(floor, workItem)), [matching('Floor.firstLabel', 'WorkItem.label')]).size, 0);
});

test('two matches that run beside the same boxes take different lanes', () => {
  const floor = withFields('Floor', [held('Line')], 'firstLabel', 'lastLabel'), line = withFields('Line', [], 'label', 'name');
  const lanesTaken = Array.from(lanesOfLinks(partsUnderVariable(variable(held('Floor')), byId(floor, line)), [matching('Floor.firstLabel', 'Line.label'), matching('Floor.lastLabel', 'Line.name')]).values());
  assert.deepEqual(lanesTaken.sort(), [0, 1]);
});

test('a set is shown with the signs of TLA+', () => {
  assert.equal(setInSigns('Texts \\cup {None}'), 'Texts ∪ None');
  assert.equal(setInSigns('[Drawers -> Seq(Payment) \\cup Texts]'), '[Drawers → Seq(Payment) ∪ Texts]');
});
