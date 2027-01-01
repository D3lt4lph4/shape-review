// The Contract tab: which rows it has, where they stand, and what the built page draws and says of
// them: node --test mockups/test/
// The graphs are those that `shape snapshot` writes for the models of src/extract/functional_model/tla/fixtures/
// (tool_shed, reading_room and loan_desk), each committed under model/tla/ in a repository of its own.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { ActorKind, httpContractRows } from '../http-contract-rows.js';
import { contractColumns, placeHttpContract } from '../http-contract-layout.js';
import { startReviewPage } from './review-page.mjs';

const PHONE_WIDTH = 362, COMPUTER_WIDTH = 932, WIDTHS = [PHONE_WIDTH, COMPUTER_WIDTH], BOX_HEIGHT = 44, TALL_BOX_HEIGHT = 78;
const readGraph = (name) => JSON.parse(fs.readFileSync(new URL('fixtures/' + name, import.meta.url), 'utf8'));
const toolShed = readGraph('tool-shed.json'), readingRoom = readGraph('reading-room.json'), loanDesk = readGraph('loan-desk.json'), withoutContract = readGraph('references-across-variables.json');
const GRAPHS = [toolShed, readingRoom, loanDesk];
const written = (row) => [row.route ? row.route.method + ' ' + row.route.address : 'no route', row.element.name, row.actorIds.map((actorId) => actorId.replace('actor:', '')).join(', ')].join(' | ');

// ---- the rows ----

test('a row for each route with its element and who does or reads it, then what only the program does', () => {
  assert.deepEqual(httpContractRows(readingRoom).rows.map(written), [
    'POST /api/book-loans | LendBook | librarian',
    'GET /api/book-loans/{id} | bookLoans | librarian',
    'GET /api/late-loans | LateLoans | librarian',
    'GET /api/opening-hours | openingHours | librarian, gate',
    'PUT /api/opening-hours | ChangeHours | librarian',
    'PUT /api/visitor-count | CountVisitor | gate',
    'no route | ForgetLateLoans | clock',
  ]);
});

test('every route is reached by a person or a service, and has a line from each', () => {
  GRAPHS.forEach((graph) => {
    const { contract, placed } = draw(graph, COMPUTER_WIDTH), kindOf = (actorId) => contract.actors.find((actor) => actor.id === actorId).kind;
    contract.rows.filter((row) => row.route).forEach((row) => {
      assert.ok(row.actorIds.length > 0, row.id);
      const routeBox = placed.routeBoxes.get(row.id);
      row.actorIds.forEach((actorId) => {
        assert.notEqual(kindOf(actorId), ActorKind.Program);
        const { stretches } = placed.actorLines.find((line) => line.actorId === actorId);
        assert.ok(stretches.some(([, [x, y]]) => x === routeBox.x && y > routeBox.y && y < routeBox.y + routeBox.height), row.id + ' ' + actorId);
      });
    });
  });
});

test('what a person and the program do has no line from the program, and says so', () => {
  const { rows } = httpContractRows(readingRoom);
  assert.deepEqual(rows.filter((row) => row.isAlsoDoneByProgram).map((row) => row.element.name), ['LendBook']);
  assert.deepEqual(rows.find((row) => row.element.name === 'ForgetLateLoans').actorIds, ['actor:clock']);
});

test('what is not served has no row', () => {
  assert.ok(readingRoom.httpContract.elementsWithoutRoute.some((elementWithoutRoute) => elementWithoutRoute.element.endsWith('/HasHours')));
  assert.ok(httpContractRows(readingRoom).rows.every((row) => row.element.name !== 'HasHours'));
});

test('the routes of one resource stand together, also where another address comes between them', () => {
  const routes = ['/api/loans', '/api/loans-of-today', '/api/loans/{id}'].map((address, index) => ({ method: 'GET', address, element: 'variable:Desk/' + index }));
  const nodes = routes.map((route) => ({ id: route.element, kind: 'variable', name: route.element }));
  const { rows } = httpContractRows({ nodes, httpContract: { routes } });
  assert.deepEqual(rows.map((row) => row.route.address), ['/api/loans', '/api/loans/{id}', '/api/loans-of-today']);
});

test('every route that a warning is about has its text, and no other', () => {
  const { rows } = httpContractRows(toolShed);
  assert.deepEqual(rows.filter((row) => row.sharedRouteText).map((row) => row.element.name), ['ChangeLongestLoan', 'CloseShed', 'toolCount', 'ToolCount', 'LendTool', 'RenewLoan', 'TakeToolBack']);
  assert.match(rows.find((row) => row.element.name === 'CloseShed').sharedRouteText, /^PUT \/api\/shed-rule: /);
  assert.ok(httpContractRows(readingRoom).rows.every((row) => row.sharedRouteText === null));
});

test('a graph without a contract has none to draw', () => { assert.equal(httpContractRows(withoutContract), null); });

// ---- where they stand ----

function draw(graph, width, boxHeight = BOX_HEIGHT) {
  const contract = httpContractRows(graph), columns = contractColumns(width, contract.actors.length), heights = (list) => new Map(list.map(({ id }) => [id, boxHeight]));
  // One route in three takes more lines than its element.
  const routeHeights = new Map(contract.rows.map(({ id }, index) => [id, index % 3 ? boxHeight : TALL_BOX_HEIGHT]));
  return { contract, columns, placed: placeHttpContract(contract, columns, { actors: heights(contract.actors), routes: routeHeights, elements: heights(contract.rows) }) };
}
const everyDrawing = () => GRAPHS.flatMap((graph) => WIDTHS.map((width) => ({ width, ...draw(graph, width) })));
const middleOf = (box) => box.y + box.height / 2;
const boxesOf = (placed) => [placed.actorBoxes, placed.routeBoxes, placed.elementBoxes].flatMap((boxes) => [...boxes.values()]);
const meet = (one, other) => one.x < other.x + other.width && other.x < one.x + one.width && one.y < other.y + other.height && other.y < one.y + one.height;
const goesThrough = ([[x1, y1], [x2, y2]], box) => Math.min(x1, x2) < box.x + box.width && Math.max(x1, x2) > box.x && Math.min(y1, y2) < box.y + box.height && Math.max(y1, y2) > box.y;
/** Whether two stretches, each along one axis, lie on each other over some length. */
function lieOnEachOther([a, b], [c, d]) {
  return [[0, 1], [1, 0]].some(([along, across]) => a[across] === b[across] && c[across] === d[across] && a[across] === c[across]
    && Math.min(Math.max(a[along], b[along]), Math.max(c[along], d[along])) > Math.max(Math.min(a[along], b[along]), Math.min(c[along], d[along])));
}

test('everything stands inside the width, and no two boxes on each other', () => {
  everyDrawing().forEach(({ width, placed }) => {
    const boxes = boxesOf(placed);
    boxes.forEach((box, index) => {
      assert.ok(box.x >= 0 && box.x + box.width <= width && box.y >= 0 && box.y + box.height <= placed.height);
      boxes.slice(index + 1).forEach((other) => assert.ok(!meet(box, other)));
    });
  });
});

test('a route is level with the element it comes from, and a line joins them', () => {
  everyDrawing().forEach(({ contract, placed }) => {
    assert.deepEqual(placed.routeLines.map((line) => line.rowId), contract.rows.filter((row) => row.route).map((row) => row.id));
    placed.routeLines.forEach(({ rowId, stretches: [[from, to]] }) => {
      const routeBox = placed.routeBoxes.get(rowId), elementBox = placed.elementBoxes.get(rowId);
      assert.deepEqual([from, to], [[routeBox.x + routeBox.width, middleOf(routeBox)], [elementBox.x, middleOf(elementBox)]]);
    });
  });
});

test('one block stands behind the routes of each resource', () => {
  const { placed } = draw(toolShed, COMPUTER_WIDTH);
  const routesOnBlocks = placed.resourceBlocks.map((block) => [...placed.routeBoxes.values()].filter((box) => meet(box, block)).length);
  assert.deepEqual(routesOnBlocks, [3, 2, 4]);
});

test('an actor has a line to each route of what it does, and to the action itself where there is no route', () => {
  everyDrawing().forEach(({ contract, placed }) => {
    contract.actors.forEach((actor) => {
      const rows = contract.rows.filter((row) => row.actorIds.includes(actor.id)), line = placed.actorLines.find((candidate) => candidate.actorId === actor.id);
      if (!rows.length) { assert.equal(line, undefined); return; }
      const ends = line.stretches.slice(-rows.length).map(([, end]) => end);
      rows.forEach((row, index) => {
        const box = placed.routeBoxes.get(row.id) || placed.elementBoxes.get(row.id);
        assert.equal(ends[index][0], box.x); assert.ok(ends[index][1] > box.y && ends[index][1] < box.y + box.height);
        assert.equal(placed.routeBoxes.has(row.id), Boolean(row.route));
      });
    });
  });
});

test('no line goes through a box, and no two lie on each other', () => {
  everyDrawing().forEach(({ placed }) => {
    const stretches = [...placed.actorLines, ...placed.routeLines].flatMap((line) => line.stretches);
    stretches.forEach((stretch, index) => {
      boxesOf(placed).forEach((box) => assert.ok(!goesThrough(stretch, box)));
      stretches.slice(index + 1).forEach((other) => assert.ok(!lieOnEachOther(stretch, other), JSON.stringify([stretch, other])));
    });
  });
});

test('without an actor the routes start at the left', () => {
  const { columns } = draw({ ...readingRoom, actors: undefined }, PHONE_WIDTH);
  assert.ok(columns.routes.x < 10); assert.ok(columns.elements.x + columns.elements.width <= PHONE_WIDTH);
});

// ---- the page ----

function openContract(graph) { const tab = startReviewPage(graph, { width: PHONE_WIDTH, height: BOX_HEIGHT }); tab.openTab('Contract'); return tab; }
const boxOf = (tab, id) => tab.contract.querySelectorAll('[data-element]').find((box) => box.dataset.element === id);

test('the tab has no bar over the drawing: there is nothing to choose', () => { assert.equal(openContract(toolShed).bar.hidden, true); });

test('the element of a route has the name of the variable, and its sheet that of the part it keeps as well', () => {
  const tab = openContract(toolShed), box = boxOf(tab, 'variable:ToolShed/toolLoans');
  assert.equal(box.textContent, 'toolLoansvariable');
  box.onclick(); assert.match(tab.sheet.textContent, /^×ToolLoankept as toolLoans, many/); assert.ok(box.classNames.includes('selected'));
});

test('only the lines of the program are dashed', () => {
  const lines = openContract(readingRoom).contract.all('path'), { actorLines, routeLines } = draw(readingRoom, PHONE_WIDTH).placed;
  assert.equal(lines.length, actorLines.length + routeLines.length);
  assert.equal(lines.filter((line) => line.classNames.includes('hc-program')).length, 1);
});

test('only the box of an action that a person and the program do says also program', () => {
  const tab = openContract(readingRoom), saying = tab.contract.querySelectorAll('.hc-also-program');
  assert.deepEqual(saying.map((words) => words.textContent), ['also program']);
  assert.match(boxOf(tab, 'action:ReadingRoom/LendBook').textContent, /also program$/);
  assert.doesNotMatch(boxOf(tab, 'action:ReadingRoom/ForgetLateLoans').textContent, /also program/);
});

test('both routes of a shared route are marked, and the warning is in the sheet of each', () => {
  const tab = openContract(toolShed), marked = tab.contract.querySelectorAll('.hc-shared');
  assert.equal(marked.length, 7);
  marked.slice(0, 2).forEach((box) => { box.onclick(); assert.match(tab.sheet.textContent, /PUT \/api\/shed-rule.*action ChangeLongestLoan and action CloseShed give the same route/); });
});

test('an element opens its sheet, and a second tap closes it', () => {
  const tab = openContract(toolShed), box = boxOf(tab, 'action:ToolShed/ForgetWornTool');
  box.onclick(); assert.match(tab.sheet.textContent, /ForgetWornToolaction.*A worn tool is not counted any more\./); assert.ok(box.classNames.includes('selected'));
  box.onclick(); assert.equal(tab.sheet.hidden, true); assert.ok(!box.classNames.includes('selected'));
});

test('an actor says what it is and does, and its lines stand out', () => {
  const tab = openContract(toolShed);
  boxOf(tab, 'actor:clock').onclick();
  assert.match(tab.sheet.textContent, /clockprogramDrops the worn tools\.DoesForgetWornTool/);
  assert.deepEqual(tab.contract.all('path').filter((line) => line.classNames.includes('selected')).map((line) => line.classNames.includes('hc-program')), [true]);
});

test('the faults stand above what could still be drawn, with their places', () => {
  const [first, second] = openContract(loanDesk).contract.children;
  assert.match(first.textContent, /There is no contract to rely on.*loans is given no shape by TypeOk model\/tla\/LoanDesk\.tla:8/);
  assert.match(second.textContent, /\/api\/loan-count/);
  assert.equal(openContract(toolShed).contract.querySelector('.hc-faults'), null);
});

test('a contract with nothing in it says so', () => {
  const tab = openContract({ ...toolShed, actors: undefined, httpContract: { routes: [] } });
  assert.equal(tab.contract.textContent, 'Nothing of this model is reached over HTTP.');
});
