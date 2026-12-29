// What is said of the guards of an action and of an assumption: node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { assumptionStanding, elementsLinkedToVariable, guardsOf, howGuardIsHeld } from '../what-holds-a-guard.js';

test('an action of a graph written before guards has none', () => {
  assert.deepEqual(guardsOf({ kind: 'action', name: 'PayIn', code: [] }), []);
});

test('a guard is held by its own mechanism, covered by an assumption, or held by nothing', () => {
  const coveredBy = { assumption: 'assumption:Desk/OnlyOneClerkWorks', reason: 'He also closes.' };
  assert.equal(howGuardIsHeld({ realisation: 'ownMechanism' }), 'held by its own mechanism');
  assert.equal(howGuardIsHeld({ realisation: 'coveredByAssumption', coveredBy }), 'covered by');
  assert.equal(howGuardIsHeld({ realisation: 'nothing' }), 'nothing in the code holds it');
  assert.equal(howGuardIsHeld({ realisation: 'nothing', coveredBy }), 'nothing in the code holds it, nor enforces');
});

test('an assumption with code is enforced and another is taken on trust', () => {
  assert.equal(assumptionStanding({ code: [{ reference: 'src/lock.rs::take', match: 'member' }] }), 'enforced by the code');
  assert.equal(assumptionStanding({ sentence: 'The clock does not go backwards.' }), 'taken on trust');
});

test('only the elements of the kind that the link leads from are found for a variable', () => {
  const nodes = [{ id: 'open', kind: 'action' }, { id: 'sell', kind: 'action' }, { id: 'closed', kind: 'eventually' }];
  const links = [{ from: 'open', to: 'desk', kind: 'changes' }, { from: 'sell', to: 'desk', kind: 'reads' }, { from: 'closed', to: 'desk', kind: 'reads' }];
  assert.deepEqual(elementsLinkedToVariable({ nodes, links }, 'desk', 'action', 'changes').map((node) => node.id), ['open']);
  assert.deepEqual(elementsLinkedToVariable({ nodes, links }, 'desk', 'eventually', 'reads').map((node) => node.id), ['closed']);
});
