// What the Model tab says of an element selected, run on the built page: node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { startModelTab } from './model-tab.mjs';

const element = (kind, name, more) => ({ id: kind + ':Desk/' + name, kind, name, status: 'unchanged', models: ['model:Desk'], sentence: name + ' says this.', cover: 'checked', ...more });
const code = (reference, match = 'member') => ({ reference, match });
const DESK = {
  repo: 'desk', base: null, head: { commit: '1' },
  nodes: [
    { id: 'model:Desk', kind: 'model', name: 'Desk', status: 'unchanged' },
    element('variable', 'deskIsOpen', { code: [] }),
    element('action', 'Open', { code: [], inSteps: { guards: [{ name: 'StillShut', sentence: 'The desk is still shut.', realisation: 'ownMechanism', code: [code('migrations/1.sql::desk_one_open', 'text')], testedBy: [code('tests/desk.rs::two_clerks', 'noItem')] }] } }),
    element('action', 'Sell', { code: [], inSteps: { guards: [{ name: 'StillOpen', sentence: 'The desk is still open.', realisation: 'coveredByAssumption', coveredBy: { assumption: 'assumption:Desk/OneClerk', reason: 'He also closes.' } }] } }),
    element('action', 'TakeBack', { code: [], inSteps: { guards: [{ name: 'StillSold', sentence: 'The ticket is still sold.', realisation: 'nothing' }] } }),
    element('action', 'Close', { code: [], oneStepReason: 'Nobody else closes.' }),
    element('eventually', 'DeskIsClosed', { statedBy: [], keptByRuns: ['runs/closed.cfg'], brokenByRuns: [] }),
    { ...element('assumption', 'OneClerk', { code: [code('src/lock.rs::take')], testedBy: [code('tests/lock.rs::second', 'text')] }), cover: undefined },
    { id: 'assumption:Desk/The clock.', kind: 'assumption', status: 'unchanged', models: ['model:Desk'], sentence: 'The clock.' },
  ],
  links: [
    { from: 'action:Desk/Open', to: 'variable:Desk/deskIsOpen', kind: 'changes' }, { from: 'action:Desk/Sell', to: 'variable:Desk/deskIsOpen', kind: 'reads' },
    { from: 'eventually:Desk/DeskIsClosed', to: 'variable:Desk/deskIsOpen', kind: 'reads' },
  ],
};
const said = (id) => { const tab = startModelTab(DESK); tab.select(id); return tab.sheet.textContent; };
const press = (sheet, text) => sheet.all('button').find((button) => button.textContent === text).onclick();

test('a variable names the actions that change it, and one of them opens with its guard', () => {
  const { sheet, select } = startModelTab(DESK);
  select('variable:Desk/deskIsOpen');
  assert.match(sheet.textContent, /Changed byOpenSooner or laterDeskIsClosed/);
  press(sheet, 'Open');
  assert.match(sheet.textContent, /Guard · StillShutThe desk is still shut\.held by its own mechanismmigrations\/1\.sql::desk_one_open/);
});

test('a test of a guard that is not in its file is said to be missing', () => {
  assert.match(said('action:Desk/Open'), /tests\/desk\.rs::two_clerks not in this file/);
});

test('a covered guard leads to its assumption, which the code enforces', () => {
  const { sheet, select } = startModelTab(DESK);
  select('action:Desk/Sell');
  assert.match(sheet.textContent, /covered by OneClerkHe also closes\./);
  press(sheet, 'OneClerk');
  assert.match(sheet.textContent, /enforced by the codeOneClerk says this\..*src\/lock\.rs::take.*Tested bytests\/lock\.rs::second/);
});

test('a guard that nothing holds says so', () => {
  assert.match(said('action:Desk/TakeBack'), /The ticket is still sold\.nothing in the code holds it$/);
});

test('an action in one step says why it needs no guard', () => {
  assert.match(said('action:Desk/Close'), /Needs no guardNobody else closes\./);
});

test('an assumption without a name is taken on trust', () => {
  assert.match(said('assumption:Desk/The clock.'), /Taken for granted.*taken on trustThe clock\./);
});

test('what must happen sooner or later says its runs, and that none shows it can fail', () => {
  assert.match(said('eventually:Desk/DeskIsClosed'), /sooner or later · checkedDeskIsClosed says this\..*Kept by the runruns\/closed\.cfgNo run shows that this can fail\./);
});
