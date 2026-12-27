// Which part hangs under which when a variable is opened: node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { partsUnderVariable, setInSigns } from '../variable-parts.js';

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

test('a variable that no set gives a part has nothing under it', () => {
  assert.deepEqual(partsUnderVariable({ id: 'ore', kind: 'variable' }, {}), []);
});

test('a set is shown with the signs of TLA+', () => {
  assert.equal(setInSigns('Texts \\cup {None}'), 'Texts ∪ None');
  assert.equal(setInSigns('[Drawers -> Seq(Payment) \\cup Texts]'), '[Drawers → Seq(Payment) ∪ Texts]');
});
