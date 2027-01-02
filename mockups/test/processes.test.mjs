// The Processes tab: the order of the statuses, the arrows, where everything stands, and what the built page draws and
// opens: node --test mockups/test/
// The graph of repair-desk.json is that which `shape snapshot` writes for the model of the fixture repair_desk.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { ProcessStepKind, processDiagrams } from '../process-steps.js';
import { ArrowCourse, HeadDirection, placeProcess } from '../process-layout.js';
import { startReviewPage } from './review-page.mjs';

const readGraph = (name) => JSON.parse(fs.readFileSync(new URL('fixtures/' + name, import.meta.url), 'utf8'));
const repairDesk = readGraph('repair-desk.json'), toolShed = readGraph('tool-shed.json');

const step = (action, kind, from, to) => ({ action: 'action:RepairDesk/' + action, kind, from, to });
/** The repair desk with other steps, over these statuses. */
const withProcess = (statuses, steps) => ({ ...repairDesk, processes: [{ part: 'part:RepairDesk/Repair', field: 'status', statuses, steps }] });
const diagramOf = (graph) => processDiagrams(graph)[0];
const ordered = (graph) => diagramOf(graph).statuses.map((status) => status.name + (status.isNeverReached ? ' (never)' : ''));
const written = (arrow) => `${arrow.fromStatus ?? 'start'} > ${arrow.toStatus}: ${arrow.actions.map((taking) => taking.action.name).join(', ')}`;

// ---- what is drawn ----

test('the statuses stand in the order a member reaches them, those of one step of the way in that of the model', () => {
  assert.deepEqual(ordered(repairDesk), ['waiting', 'in_repair', 'given_up', 'repaired']);
  assert.deepEqual(ordered(withProcess(['done', 'new'], [step('TakeInTool', ProcessStepKind.Creates, [], ['new']), step('EndRepair', ProcessStepKind.Moves, ['new'], ['done'])])), ['new', 'done']);
});

test('a status that no member comes to is last and says so, also one reached only from such a one', () => {
  const graph = withProcess(['lost', 'found', 'new'], [step('TakeInTool', ProcessStepKind.Creates, [], ['new']), step('EndRepair', ProcessStepKind.Moves, ['lost'], ['found'])]);
  assert.deepEqual(ordered(graph), ['new', 'lost (never)', 'found (never)']);
});

test('one arrow for each pair of statuses, from the start for what creates, with every action that takes it', () => {
  assert.deepEqual(diagramOf(repairDesk).arrows.map(written), [
    'start > waiting: TakeInTool', 'waiting > in_repair: StartRepair', 'in_repair > repaired: EndRepair', 'in_repair > given_up: EndRepair',
    'repaired > waiting: ReopenRepair', 'given_up > waiting: ReopenRepair', 'waiting > given_up: GiveUpOldRepairs',
  ]);
  const merged = withProcess(['new', 'done'], [step('TakeInTool', ProcessStepKind.Creates, [], ['new']), step('EndRepair', ProcessStepKind.Moves, ['new'], ['done']), step('StartRepair', ProcessStepKind.Moves, ['new'], ['done'])]);
  assert.deepEqual(diagramOf(merged).arrows.map(written), ['start > new: TakeInTool', 'new > done: EndRepair, StartRepair']);
});

test('each action has its route and its actors, and one that only the program does says program', () => {
  const takings = new Map(diagramOf(repairDesk).arrows.flatMap((arrow) => arrow.actions).map((taking) => [taking.action.name, taking]));
  assert.deepEqual(takings.get('TakeInTool').routes.map((route) => route.method + ' ' + route.address), ['POST /api/repairs']);
  assert.deepEqual(takings.get('TakeInTool').actorNames, ['owner']);
  assert.deepEqual(takings.get('EndRepair').actorNames, ['repairer']);
  assert.deepEqual(takings.get('GiveUpOldRepairs').routes, []);
  assert.deepEqual(takings.get('GiveUpOldRepairs').actorNames, ['program']);
});

// ---- where it stands ----

const LABEL = { width: 120, height: 49 }, STATUS = { width: 90, height: 40 };
function place(diagram) {
  return placeProcess(diagram, { statuses: new Map(diagram.statuses.map(({ name }) => [name, STATUS])), labels: new Map(diagram.arrows.map(({ id }) => [id, LABEL])) });
}
const meet = (one, other) => one.x < other.x + other.width && other.x < one.x + one.width && one.y < other.y + other.height && other.y < one.y + one.height;
const goesThrough = ([[x1, y1], [x2, y2]], box) => Math.min(x1, x2) < box.x + box.width && Math.max(x1, x2) > box.x && Math.min(y1, y2) < box.y + box.height && Math.max(y1, y2) > box.y;
/** Whether two stretches, each along one axis, lie on each other over some length. */
function lieOnEachOther([a, b], [c, d]) {
  return [[0, 1], [1, 0]].some(([along, across]) => a[across] === b[across] && c[across] === d[across] && a[across] === c[across]
    && Math.min(Math.max(a[along], b[along]), Math.max(c[along], d[along])) > Math.max(Math.min(a[along], b[along]), Math.min(c[along], d[along])));
}
const ALL_KINDS = withProcess(['a', 'b', 'c', 'd', 'e'], [
  step('TakeInTool', ProcessStepKind.Creates, [], ['a', 'c']), step('StartRepair', ProcessStepKind.Moves, ['a'], ['b']), step('EndRepair', ProcessStepKind.Moves, ['b'], ['c', 'd', 'b']),
  step('ReopenRepair', ProcessStepKind.Moves, ['d', 'c', 'b'], ['a']), step('GiveUpOldRepairs', ProcessStepKind.Moves, ['a', 'd'], ['d', 'c', 'a']), step('EndRepair', ProcessStepKind.Moves, ['e'], ['a', 'd']),
]);
const DIAGRAMS = [diagramOf(repairDesk), diagramOf(ALL_KINDS)];
const courseOf = (diagram, placed, from, to) => placed.arrowLines.find((line) => line.arrowId === diagram.arrows.find((arrow) => arrow.fromStatus === from && arrow.toStatus === to).id);

test('an arrow runs along the row to the next status, above it over one, under it back, and under its own status', () => {
  const diagram = diagramOf(ALL_KINDS), placed = place(diagram), rowY = placed.startDot.y;
  const yOfRun = (line) => line.stretches[Math.floor(line.stretches.length / 2)][0][1];
  const along = courseOf(diagram, placed, null, 'a'), over = courseOf(diagram, placed, null, 'c'), back = courseOf(diagram, placed, 'd', 'a'), own = courseOf(diagram, placed, 'b', 'b');
  assert.deepEqual([along, over, back, own].map((line) => line.course), [ArrowCourse.AlongRow, ArrowCourse.Above, ArrowCourse.Under, ArrowCourse.ToItself]);
  assert.equal(yOfRun(along), rowY); assert.ok(yOfRun(over) < rowY - STATUS.height / 2);
  assert.ok(yOfRun(back) > rowY + STATUS.height / 2); assert.ok(yOfRun(own) > rowY + STATUS.height / 2); assert.ok(yOfRun(own) < yOfRun(back));
  assert.deepEqual([along, over, back, own].map((line) => line.head.direction), [HeadDirection.Right, HeadDirection.Down, HeadDirection.Up, HeadDirection.Up]);
  assert.ok(back.head.x < back.stretches[0][0][0]);
});

test('the statuses stand in one row from left to right, after the start dot', () => {
  const diagram = diagramOf(repairDesk), placed = place(diagram), boxes = diagram.statuses.map(({ name }) => placed.statusBoxes.get(name));
  boxes.forEach((box, index) => {
    assert.equal(box.y + box.height / 2, placed.startDot.y);
    assert.ok(box.x > (index ? boxes[index - 1].x + boxes[index - 1].width : placed.startDot.x + placed.startDot.radius));
  });
});

test('no names lie on names or a status, no arrow goes through either, and no two arrows lie on each other', () => {
  DIAGRAMS.forEach((diagram) => {
    const placed = place(diagram), boxes = [...placed.statusBoxes.values(), ...placed.labelBoxes.values()];
    assert.equal(placed.labelBoxes.size, diagram.arrows.length);
    boxes.forEach((box, index) => {
      assert.ok(box.x >= 0 && box.x + box.width <= placed.width && box.y >= 0 && box.y + box.height <= placed.height, JSON.stringify(box));
      boxes.slice(index + 1).forEach((other) => assert.ok(!meet(box, other), JSON.stringify([box, other])));
    });
    const stretches = placed.arrowLines.flatMap((line) => line.stretches);
    stretches.forEach((stretch, index) => {
      boxes.forEach((box) => assert.ok(!goesThrough(stretch, box), JSON.stringify([stretch, box])));
      stretches.slice(index + 1).forEach((other) => assert.ok(!lieOnEachOther(stretch, other), JSON.stringify([stretch, other])));
    });
  });
});

test('every arrow ends on the side of the status it leads to', () => {
  DIAGRAMS.forEach((diagram) => {
    const placed = place(diagram);
    placed.arrowLines.forEach((line) => {
      const box = placed.statusBoxes.get(diagram.arrows.find((arrow) => arrow.id === line.arrowId).toStatus);
      const { x, y, direction } = line.head;
      if (direction === HeadDirection.Right) assert.equal(x, box.x); else { assert.ok(x > box.x && x < box.x + box.width); assert.equal(y, direction === HeadDirection.Down ? box.y : box.y + box.height); }
    });
  });
});

test('without a step that creates there is no start dot', () => {
  const diagram = diagramOf(withProcess(['new', 'done'], [step('EndRepair', ProcessStepKind.Moves, ['new'], ['done'])]));
  assert.equal(place(diagram).startDot, null);
});

// ---- the page ----

const PHONE = { width: 362, height: 44 };
function openProcesses(graph) { const page = startReviewPage(graph, PHONE); page.openTab('Processes'); return page; }
const buttonsNamed = (page, text) => page.processes.all('button').filter((button) => button.textContent === text);

test('the tab stands between Contract and Rules, and only where there is a process', () => {
  assert.deepEqual(startReviewPage(repairDesk).tabNames(), ['Findings', 'State', 'Contract', 'Processes', 'Rules', 'Entry points']);
  assert.ok(!startReviewPage({ ...repairDesk, processes: [] }).tabNames().includes('Processes'));
  assert.ok(!startReviewPage(toolShed).tabNames().includes('Processes'));
});

test('a graph without processes leaves the tab for one of the model', () => {
  const page = openProcesses(repairDesk);
  page.show(toolShed); assert.equal(page.shownTab(), 'State'); assert.equal(page.processes.textContent, '');
});

test('the tab draws each process under its part and field, with no bar over it', () => {
  const page = openProcesses(repairDesk);
  assert.equal(page.processes.hidden, false); assert.equal(page.contract.hidden, true); assert.equal(page.bar.hidden, true);
  assert.deepEqual(page.processes.querySelectorAll('.pr-title').map((title) => title.textContent), ['Repair.status']);
  assert.deepEqual(page.processes.querySelectorAll('.pr-status').map((box) => box.textContent), ['waiting', 'in_repair', 'given_up', 'repaired']);
  assert.equal(page.processes.querySelectorAll('.pr-label').length, 7);
  assert.equal(page.processes.all('path').filter((path) => path.classNames.includes('pr-head')).length, 7);
});

test('a status never reached is marked and says so', () => {
  const page = openProcesses(withProcess(['new', 'lost'], [step('TakeInTool', ProcessStepKind.Creates, [], ['new'])]));
  assert.deepEqual(page.processes.querySelectorAll('.pr-never-reached').map((box) => box.textContent), ['lostnever reached']);
});

test('under the name of an action stand its route, as the contract writes it, and its actors', () => {
  const blocks = openProcesses(repairDesk).processes.querySelectorAll('.pr-taking').map((block) => block.textContent);
  assert.ok(blocks.includes('TakeInToolPOST/api/repairsowner'), blocks.join(' / '));
  assert.ok(blocks.includes('GiveUpOldRepairsprogram'));
});

test('a tap on the name of an action opens its sheet, which leads to the contract and back', () => {
  const page = openProcesses(repairDesk), [name] = buttonsNamed(page, 'StartRepair');
  name.onclick();
  assert.match(page.sheet.textContent, /^×StartRepairaction/); assert.ok(name.classNames.includes('selected'));
  page.sheet.all('button').find((button) => button.textContent === 'PATCH/api/repairs/{id}').onclick();
  assert.equal(page.shownTab(), 'Contract');
  page.sheet.all('button').find((button) => button.textContent === 'back').onclick();
  assert.equal(page.shownTab(), 'Processes'); assert.match(page.sheet.textContent, /^×StartRepairaction/);
});

test('a tap on the title opens the sheet of the part', () => {
  const page = openProcesses(repairDesk);
  page.processes.querySelector('.pr-title').onclick();
  assert.match(page.sheet.textContent, /^×Repairkept as repairs, many/);
});
