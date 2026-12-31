// What the Model tab says of an element selected, run on the built page: node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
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

// ---- who does an element, and how it is reached over HTTP ----

const readGraph = (name) => JSON.parse(fs.readFileSync(new URL('fixtures/' + name, import.meta.url), 'utf8'));
const toolShed = readGraph('tool-shed.json'), readingRoom = readGraph('reading-room.json');
const sheetOf = (graph, id) => { const tab = startModelTab(graph); tab.select(id); return tab; };
/** What stands between the sentence of an element and the next section. */
const overHttp = (graph, id) => { const list = sheetOf(graph, id).sheet.querySelector('.mv-reach'); return list && list.children.map((line) => line.textContent); };

test('an action says who does it and its route', () => {
  assert.deepEqual(overHttp(readingRoom, 'action:ReadingRoom/ChangeHours'), ['librarian, person', 'PUT/api/opening-hours']);
  assert.deepEqual(overHttp(readingRoom, 'action:ReadingRoom/LendBook'), ['librarian, person', 'clock, program', 'POST/api/book-loans']);
  assert.match(sheetOf(readingRoom, 'action:ReadingRoom/ChangeHours').sheet.textContent, /The librarian sets the hours\.librarian, personPUT\/api\/opening-hours/);
});

test('an action that only the program does says who, and no more', () => {
  assert.deepEqual(overHttp(readingRoom, 'action:ReadingRoom/ForgetLateLoans'), ['clock, program']);
});

test('an actor named after its kind is said once', () => {
  const graph = { ...readingRoom, actors: readingRoom.actors.map((actor) => (actor.name === 'clock' ? { ...actor, name: 'program' } : actor)) };
  graph.nodes = graph.nodes.map((node) => (node.actors ? { ...node, actors: node.actors.map((name) => (name === 'clock' ? 'program' : name)) } : node));
  assert.deepEqual(overHttp(graph, 'action:ReadingRoom/ForgetLateLoans'), ['program']);
});

test('a served variable says its own route, not those of the actions at the same address', () => {
  assert.deepEqual(overHttp(readingRoom, 'variable:ReadingRoom/openingHours'), ['GET/api/opening-hours']);
  assert.deepEqual(overHttp(readingRoom, 'stateFunction:ReadingRoom/LateLoans'), ['GET/api/late-loans']);
});

test('what is not served says nothing of HTTP', () => {
  assert.equal(overHttp(readingRoom, 'stateFunction:ReadingRoom/HasHours'), null);
  assert.equal(overHttp(readingRoom, 'variable:ReadingRoom/visitorCount'), null);
});

test('a shared route has the text of its warning under it', () => {
  const [, line] = overHttp(toolShed, 'action:ToolShed/CloseShed');
  assert.match(line, /^PUT\/api\/shed-rulePUT \/api\/shed-rule: action ChangeLongestLoan and action CloseShed give the same route/);
  assert.equal(overHttp(toolShed, 'variable:ToolShed/shedRule').join(), 'GET/api/shed-rule');
});

test('the sheets of a graph without a contract are unchanged', () => {
  const tab = sheetOf({ ...readingRoom, httpContract: undefined }, 'action:ReadingRoom/ChangeHours');
  assert.equal(tab.sheet.querySelector('.mv-reach'), null);
  assert.match(tab.sheet.textContent, /The librarian sets the hours\.(?!librarian)/);
});

const pressedMode = (tab) => tab.bar.all('button').find((button) => button.attributes['aria-pressed'] === 'true').textContent;
const backOf = (tab) => tab.sheet.querySelector('.mv-back');
/** A tap on the first actor or route that the sheet names. */
const tapFirstOfSheet = (tab) => tab.sheet.querySelector('.mv-reach').all('button')[0].onclick();

test('the sheet reached in the contract leads back to the mode and the element left', () => {
  const tab = startModelTab(toolShed);
  press(tab.bar, 'Rules');
  tab.rules.querySelectorAll('.ru-read').find((name) => name.textContent === 'shedRule').onclick({ stopPropagation: () => {} });
  tapFirstOfSheet(tab);
  assert.equal(pressedMode(tab), 'Contract'); assert.equal(backOf(tab).textContent, 'back');
  backOf(tab).onclick();
  assert.equal(pressedMode(tab), 'Rules'); assert.match(tab.sheet.textContent, /^×shedRulevariable/); assert.equal(backOf(tab), null);
});

test('back returns to an action by variable, one level only', () => {
  const tab = sheetOf(readingRoom, 'action:ReadingRoom/ChangeHours');
  tapFirstOfSheet(tab);
  backOf(tab).onclick();
  assert.equal(pressedMode(tab), 'By variable'); assert.match(tab.sheet.textContent, /^×ChangeHoursaction/); assert.equal(backOf(tab), null);
});

test('the way back is gone once something else is selected, and none is offered within the contract', () => {
  const tab = sheetOf(readingRoom, 'action:ReadingRoom/ChangeHours');
  tapFirstOfSheet(tab);
  press(tab.sheet, 'ChangeHours');
  assert.equal(backOf(tab), null);
  tapFirstOfSheet(tab);
  assert.equal(pressedMode(tab), 'Contract'); assert.equal(backOf(tab), null);
});

test('a tap on an actor or on a route of a sheet shows it in the contract', () => {
  [['librarian, person', /^×backlibrarianperson/], ['PUT/api/opening-hours', /^×backPUT \/api\/opening-hoursroute/]].forEach(([lineText, saidOfIt]) => {
    const tab = sheetOf(readingRoom, 'action:ReadingRoom/ChangeHours');
    tab.sheet.querySelector('.mv-reach').children.find((line) => line.textContent === lineText).all('button')[0].onclick();
    assert.match(tab.sheet.textContent, saidOfIt);
    assert.equal(tab.bar.all('button').find((button) => button.textContent === 'Contract').attributes['aria-pressed'], 'true');
    assert.equal(tab.contract.querySelectorAll('.selected').length, 1);
  });
});
