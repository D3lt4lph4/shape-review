// Which findings the page shows, leaving out those about what the Model tab does not draw: node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { findingsOfState } from '../state-findings.js';

const fault = (kind, text) => ({ kind, text, place: { file: 'model/tla/Till.tla', line: 8 } });
const unclassified = { kind: 'modelUnclassified', text: 'The TLA+ model holds 2 things that could not be classified.', evidence: [] };
const codeMissing = { kind: 'modelCodeMissing', text: 'The model names code that does not exist (2 references).', element: 'action:Till/PayIn', evidence: [] };

test('an invariant without a test is shown', () => {
  const withoutTest = { kind: 'invariantWithoutTest', text: 'No test states 4 invariants.', element: 'invariant:Till/Balanced', evidence: [] };
  assert.deepEqual(findingsOfState({ nodes: [], findings: [withoutTest] }), [withoutTest]);
});

test('the missing tests and code of the rules are shown', () => {
  const nodes = [
    { kind: 'invariant', id: 'invariant:Till/Balanced', name: 'Balanced', code: [{ reference: 'migrations/1.sql::till_balanced', match: 'noItem' }], statedBy: [{ reference: 'tests/gone.rs::one', match: 'noFile' }] },
    { kind: 'eventually', id: 'eventually:Till/TillsClose', name: 'TillsClose', statedBy: [{ reference: 'tests/till.rs::closes', match: 'noItem' }] },
  ];
  const [finding] = findingsOfState({ nodes, findings: [codeMissing] });
  assert.equal(finding.element, 'invariant:Till/Balanced');
  assert.deepEqual(finding.evidence.map((evidence) => evidence.text), ['Balanced: no till_balanced in migrations/1.sql', 'Balanced: no file tests/gone.rs', 'TillsClose: no closes in tests/till.rs']);
});

test('an invariant over two parts that is no reference is shown', () => {
  const [finding] = findingsOfState({ nodes: [], findings: [unclassified], modelFaults: [fault('changeOutsideNext', 'Put changes ore'), fault('invariantOverTwoParts', 'OreLies is an invariant over two parts')] });
  assert.equal(finding.text, 'The TLA+ model holds 1 thing that could not be classified.');
  assert.deepEqual(finding.evidence, [{ text: 'model/tla/Till.tla:8: OreLies is an invariant over two parts' }]);
});

test('nothing is shown as unclassified when it is all about actions', () => {
  assert.deepEqual(findingsOfState({ nodes: [], findings: [unclassified], modelFaults: [fault('unfollowedNext', 'an alternative of Next')] }), []);
});

test('the missing code of a part is shown and that of an action is not', () => {
  const nodes = [{ kind: 'action', id: 'action:Till/PayIn', name: 'PayIn', code: [{ reference: 'src/till.rs::pay', match: 'noItem' }] }, { kind: 'part', id: 'part:Till/Payment', name: 'Payment', code: [{ reference: 'src/till.rs::Payment', match: 'noItem' }] }];
  const [finding] = findingsOfState({ nodes, findings: [codeMissing] });
  assert.equal(finding.element, 'part:Till/Payment');
  assert.deepEqual(finding.evidence, [{ text: 'Payment: no Payment in src/till.rs', element: 'part:Till/Payment' }]);
});

test('the missing code of a guard and of an assumption is shown', () => {
  const guard = { name: 'StillShut', code: [{ reference: 'src/till.rs::lock', match: 'noItem' }], testedBy: [{ reference: 'tests/till.rs::two', match: 'text' }] };
  const nodes = [{ kind: 'action', id: 'action:Till/PayIn', name: 'PayIn', code: [], inSteps: { guards: [guard] } }, { kind: 'assumption', id: 'assumption:Till/OneClerk', name: 'OneClerk', testedBy: [{ reference: 'tests/gone.rs::one', match: 'noFile' }] }];
  const [finding] = findingsOfState({ nodes, findings: [codeMissing] });
  assert.deepEqual(finding.evidence, [{ text: 'PayIn: no lock in src/till.rs', element: 'action:Till/PayIn' }, { text: 'OneClerk: no file tests/gone.rs', element: 'assumption:Till/OneClerk' }]);
});

test('a guard that nothing in the code holds is shown', () => {
  const heldByNothing = { kind: 'guardWithoutMechanism', text: 'Nothing in the code holds 1 guard of an action.', element: 'action:Till/PayIn', evidence: [] };
  assert.deepEqual(findingsOfState({ nodes: [], findings: [heldByNothing] }), [heldByNothing]);
});

test('a finding about the code stays as it is', () => {
  const cycle = { kind: 'cycle', text: 'two modules depend on each other', evidence: [] };
  assert.deepEqual(findingsOfState({ nodes: [], findings: [cycle] }), [cycle]);
});

test('the graph keeps every finding', () => {
  const graph = { nodes: [], findings: [codeMissing] };
  findingsOfState(graph); assert.equal(graph.findings.length, 1);
});
