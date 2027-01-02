// The Contract tab: which rows it has, where they stand, and what the built page draws and says of
// them: node --test mockups/test/
// The graphs are those that `shape snapshot` writes for the models of src/extract/functional_model/tla/fixtures/
// (tool_shed, reading_room, loan_desk, repair_desk and bike_hire), each committed under model/tla/ in a repository of its
// own.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { ActorKind, addressWithQuery, httpContractRows } from '../http-contract-rows.js';
import { contractColumns, placeHttpContract } from '../http-contract-layout.js';
import { startReviewPage } from './review-page.mjs';

const PHONE_WIDTH = 362, COMPUTER_WIDTH = 932, WIDTHS = [PHONE_WIDTH, COMPUTER_WIDTH], BOX_HEIGHT = 44, TALL_BOX_HEIGHT = 78;
const readGraph = (name) => JSON.parse(fs.readFileSync(new URL('fixtures/' + name, import.meta.url), 'utf8'));
const toolShed = readGraph('tool-shed.json'), repairDesk = readGraph('repair-desk.json'), readingRoom = readGraph('reading-room.json'), loanDesk = readGraph('loan-desk.json'), withoutContract = readGraph('references-across-variables.json');
const bikeHire = readGraph('bike-hire.json');
const GRAPHS = [toolShed, repairDesk, readingRoom, loanDesk, bikeHire];
const writtenRoute = (route) => route.method + ' ' + addressWithQuery(route);
const written = (row) => [row.route ? writtenRoute(row.route) : 'no route', row.element.name, row.actorIds.map((actorId) => actorId.replace('actor:', '')).join(', ')].join(' | ');

// ---- the rows ----

test('a row for each route with its element and who does or reads it, then what only the program does', () => {
  assert.deepEqual(httpContractRows(readingRoom).rows.map(written), [
    'GET /api/book-loans | bookLoans | librarian',
    'GET /api/book-loans?only=late-loans | LateLoans | librarian',
    'POST /api/book-loans | LendBook | librarian',
    'GET /api/book-loans/{id} | bookLoans | librarian',
    'GET /api/opening-hours | openingHours | librarian, gate',
    'PUT /api/opening-hours | ChangeHours | librarian',
    'PUT /api/visitor-count | CountVisitor | gate',
    'no route | ForgetLateLoans | clock',
  ]);
});

test('every route is reached by a person or a service, and has a line from each', () => {
  GRAPHS.forEach((graph) => {
    const { contract, placed } = draw(graph, COMPUTER_WIDTH), kindOf = (actorId) => contract.actors.find((actor) => actor.id === actorId).kind;
    contract.routes.forEach((route) => {
      assert.ok(route.actorIds.length > 0, route.id);
      const routeBox = placed.routeBoxes.get(route.id);
      route.actorIds.forEach((actorId) => {
        assert.notEqual(kindOf(actorId), ActorKind.Program);
        const { stretches } = placed.actorLines.find((line) => line.actorId === actorId);
        assert.equal(stretches.filter(([, [x, y]]) => x === routeBox.x && y > routeBox.y && y < routeBox.y + routeBox.height).length, 1, route.id + ' ' + actorId);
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

const namesBehind = (contract, route) => contract.rows.filter((row) => row.route === route).map((row) => row.element.name);

test('one route for each method and address, with the elements behind it in the order of the graph', () => {
  const contract = httpContractRows(toolShed);
  assert.deepEqual(contract.routes.map((route) => [writtenRoute(route), namesBehind(contract, route)]), [
    ['GET /api/shed-rule', ['shedRule']],
    ['PUT /api/shed-rule', ['ChangeLongestLoan', 'CloseShed']],
    ['GET /api/tool-count', ['toolCount', 'ToolCount']],
    ['GET /api/tool-loans', ['toolLoans']],
    ['POST /api/tool-loans', ['LendTool']],
    ['DELETE /api/tool-loans/{id}', ['TakeToolBack']],
    ['GET /api/tool-loans/{id}', ['toolLoans']],
    ['PATCH /api/tool-loans/{id}', ['RenewLoan']],
  ]);
});

test('elements of one route listed apart from each other still stand together', () => {
  const listed = [['POST', 'Lend'], ['GET', 'loans'], ['POST', 'Renew']].map(([method, name]) => ({ method, address: '/api/loans', element: 'action:Desk/' + name }));
  const nodes = listed.map((route) => ({ id: route.element, kind: 'action', name: route.element.split('/')[1] }));
  const contract = httpContractRows({ nodes, httpContract: { routes: listed } });
  assert.deepEqual(contract.routes.map(writtenRoute), ['POST /api/loans', 'GET /api/loans']);
  assert.deepEqual(contract.rows.map((row) => row.element.name), ['Lend', 'Renew', 'loans']);
});

test('a box names who does its element only where the route has an actor the element has not', () => {
  const repairDeskRows = httpContractRows(repairDesk).rows;
  assert.deepEqual(repairDeskRows.filter((row) => row.route && row.route.method === 'PATCH').map((row) => [row.element.name, row.actorNamesOnBox.join()]),
    [['StartRepair', 'repairer'], ['EndRepair', 'repairer'], ['ReopenRepair', 'owner']]);
  assert.deepEqual(repairDeskRows.filter((row) => row.route && row.route.method === 'POST').flatMap((row) => row.actorNamesOnBox), []);
  assert.deepEqual(repairDeskRows.filter((row) => !row.route || row.route.method === 'GET').flatMap((row) => row.actorNamesOnBox), []);
  assert.deepEqual(httpContractRows(toolShed).rows.flatMap((row) => row.actorNamesOnBox), []);
});

test('every route that a warning is about has its text, and no other', () => {
  const { routes } = httpContractRows(toolShed);
  assert.deepEqual(routes.filter((route) => route.sharedRouteText).map(writtenRoute), ['PUT /api/shed-rule', 'GET /api/tool-count']);
  assert.match(routes.find((route) => writtenRoute(route) === 'PUT /api/shed-rule').sharedRouteText, /^PUT \/api\/shed-rule: /);
  assert.ok(httpContractRows(readingRoom).routes.every((route) => route.sharedRouteText === null));
});

test('a graph without a contract has none to draw', () => { assert.equal(httpContractRows(withoutContract), null); });

// ---- where they stand ----

function draw(graph, width, boxHeight = BOX_HEIGHT) {
  const contract = httpContractRows(graph), columns = contractColumns(width, contract.actors.length), heights = (list) => new Map(list.map(({ id }) => [id, boxHeight]));
  // One route in three takes more lines than its element.
  const routeHeights = new Map(contract.routes.map(({ id }, index) => [id, index % 3 ? boxHeight : TALL_BOX_HEIGHT]));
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

test('a straight line leads from a route to each element behind it, level with the element', () => {
  everyDrawing().forEach(({ contract, placed }) => {
    assert.deepEqual(placed.routeLines.map((line) => line.rowId), contract.rows.filter((row) => row.route).map((row) => row.id));
    assert.deepEqual([...placed.routeBoxes.keys()], contract.routes.map((route) => route.id));
    placed.routeLines.forEach(({ rowId, stretches: [[from, to]] }) => {
      const routeBox = placed.routeBoxes.get(contract.rows.find((row) => row.id === rowId).route.id), elementBox = placed.elementBoxes.get(rowId);
      assert.deepEqual([from, to], [[routeBox.x + routeBox.width, middleOf(elementBox)], [elementBox.x, middleOf(elementBox)]]);
      assert.ok(from[1] > routeBox.y && from[1] < routeBox.y + routeBox.height, rowId);
    });
  });
});

test('a route with one element is level with it and keeps its own height', () => {
  const { contract, placed } = draw(readingRoom, COMPUTER_WIDTH);
  contract.routes.forEach((route, index) => {
    const row = contract.rows.find((candidate) => candidate.route === route), routeBox = placed.routeBoxes.get(route.id);
    assert.equal(routeBox.height, index % 3 ? BOX_HEIGHT : TALL_BOX_HEIGHT);
    assert.equal(middleOf(routeBox), middleOf(placed.elementBoxes.get(row.id)));
  });
});

test('the elements stand from the top down in the order of the rows', () => {
  everyDrawing().forEach(({ contract, placed }) => {
    const tops = contract.rows.map((row) => placed.elementBoxes.get(row.id).y);
    assert.deepEqual(tops, [...tops].sort((one, other) => one - other));
  });
});

test('one block stands behind the routes of each resource', () => {
  const { placed } = draw(toolShed, COMPUTER_WIDTH);
  const routesOnBlocks = placed.resourceBlocks.map((block) => [...placed.routeBoxes.values()].filter((box) => meet(box, block)).length);
  assert.deepEqual(routesOnBlocks, [2, 1, 5]);
});

test('an actor has one line end at each route it reaches, and at the action itself where there is no route', () => {
  everyDrawing().forEach(({ contract, placed }) => {
    contract.actors.forEach((actor) => {
      const boxes = [
        ...contract.routes.filter((route) => route.actorIds.includes(actor.id)).map((route) => placed.routeBoxes.get(route.id)),
        ...contract.rows.filter((row) => !row.route && row.actorIds.includes(actor.id)).map((row) => placed.elementBoxes.get(row.id)),
      ], line = placed.actorLines.find((candidate) => candidate.actorId === actor.id);
      if (!boxes.length) { assert.equal(line, undefined); return; }
      const ends = line.stretches.slice(-boxes.length).map(([, end]) => end);
      boxes.forEach((box, index) => { assert.equal(ends[index][0], box.x); assert.ok(ends[index][1] > box.y && ends[index][1] < box.y + box.height); });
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

const routeBoxesOf = (tab) => tab.contract.querySelectorAll('.hc-route');

test('a shared route is one box, unmarked, and its sheet has the warning and every element behind it', () => {
  const tab = openContract(toolShed), boxes = routeBoxesOf(tab);
  assert.equal(boxes.length, 8);
  assert.deepEqual(boxes.map((box) => box.textContent), ['GET/api/shed-rule', 'PUT/api/shed-rule', 'GET/api/tool-count', 'GET/api/tool-loans', 'POST/api/tool-loans', 'DELETE/api/tool-loans/{id}', 'GET/api/tool-loans/{id}', 'PATCH/api/tool-loans/{id}']);
  boxes[1].onclick();
  assert.match(tab.sheet.textContent, /PUT \/api\/shed-rule.*action ChangeLongestLoan and action CloseShed give the same route.*Comes fromChangeLongestLoanCloseShed/);
  assert.ok(boxes[1].classNames.includes('selected'));
});

test('the route named on the sheet of an action selects its one box', () => {
  const tab = openContract(toolShed);
  boxOf(tab, 'action:ToolShed/RenewLoan').onclick();
  tab.sheet.querySelector('.mv-route').onclick();
  assert.deepEqual(tab.contract.querySelectorAll('.selected').map((box) => box.textContent), ['PATCH/api/tool-loans/{id}']);
});

test('the boxes behind a route of several actors name who does each', () => {
  const tab = openContract(repairDesk);
  assert.match(boxOf(tab, 'action:RepairDesk/ReopenRepair').textContent, /actionby owner$/);
  assert.match(boxOf(tab, 'action:RepairDesk/StartRepair').textContent, /actionby repairer$/);
  assert.equal(openContract(toolShed).contract.querySelector('.hc-done-by'), null);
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

// ---- queries, joined values, PATCH and DELETE, and the faults of joining ----

const rowsOfRoute = (contract, written) => contract.rows.filter((row) => row.route && writtenRoute(row.route) === written);

test('a route with a query is a route of its own, directly under the list of its variable', () => {
  const contract = httpContractRows(bikeHire);
  assert.deepEqual(contract.routes.map(writtenRoute), [
    'GET /api/hire-price', 'GET /api/hire-price?only=price-to-pay', 'PUT /api/hire-price',
    'GET /api/hires', 'GET /api/hires?only=latest-running-hire', 'GET /api/hires?only=running-hires', 'POST /api/hires',
    'DELETE /api/hires/{id}', 'GET /api/hires/{id}', 'PATCH /api/hires/{id}', 'GET /api/hires-lasting',
  ]);
  assert.deepEqual(namesBehind(contract, contract.routes.find((route) => route.query === 'only=running-hires')), ['RunningHires']);
  assert.equal(new Set(contract.routes.map((route) => route.id)).size, contract.routes.length);
});

test('a selection of a variable that is not served stands where the graph lists it', () => {
  const listed = [{ method: 'GET', address: '/api/loans', query: 'only=late-loans', element: 'stateFunction:Desk/LateLoans' }, { method: 'POST', address: '/api/loans', element: 'action:Desk/Lend' }];
  const nodes = listed.map((route) => ({ id: route.element, kind: 'stateFunction', name: route.element.split('/')[1] }));
  assert.deepEqual(httpContractRows({ nodes, httpContract: { routes: listed } }).routes.map(writtenRoute), ['GET /api/loans?only=late-loans', 'POST /api/loans']);
});

test('a box of a route writes its query in its address, and the sheet in its title', () => {
  const tab = openContract(bikeHire), box = routeBoxesOf(tab).find((route) => route.textContent === 'GET/api/hires?only=running-hires');
  box.onclick();
  assert.match(tab.sheet.textContent, /^×GET \/api\/hires\?only=running-hiresrouteComes fromRunningHires$/);
  assert.equal(tab.contract.querySelectorAll('.selected').length, 1);
});

test('a joined value stands at both reads of its collection, after what the route comes from', () => {
  const contract = httpContractRows(bikeHire);
  ['GET /api/hires', 'GET /api/hires/{id}'].forEach((written) => {
    assert.deepEqual(rowsOfRoute(contract, written).map((row) => [row.element.name, row.isJoined, row.actorNamesOnBox.join()]), [['hires', false, ''], ['HireCosts', true, 'hirer']]);
  });
  assert.equal(contract.rows.filter((row) => row.isJoined).length, 2);
  const { placed } = draw(bikeHire, PHONE_WIDTH);
  contract.rows.filter((row) => row.isJoined).forEach((row) => {
    const line = placed.routeLines.find((candidate) => candidate.rowId === row.id), routeBox = placed.routeBoxes.get(row.route.id);
    assert.equal(line.stretches[0][0][0], routeBox.x + routeBox.width);
  });
});

test('the sheet of a route tells what it also carries from what it comes from', () => {
  const tab = openContract(bikeHire);
  routeBoxesOf(tab).find((route) => route.textContent === 'GET/api/hires/{id}').onclick();
  assert.match(tab.sheet.textContent, /Comes fromhiresAlso carriesHireCosts$/);
  boxOf(tab, 'stateFunction:BikeHire/HireCosts').onclick();
  assert.deepEqual(tab.sheet.querySelectorAll('.mv-route').map((route) => route.textContent), ['GET/api/hires', 'GET/api/hires/{id}']);
});

test('PATCH and DELETE are filled as what changes something, GET is not', () => {
  const badges = openContract(bikeHire).contract.querySelectorAll('.hc-method');
  badges.forEach((badge) => assert.equal(badge.classNames.includes('hc-changes'), badge.textContent !== 'GET', badge.textContent));
  assert.deepEqual([...new Set(badges.map((badge) => badge.textContent))].sort(), ['DELETE', 'GET', 'PATCH', 'POST', 'PUT']);
});

test('the faults of joining are shown as the others are', () => {
  const faults = ['joinsUnservedCollection', 'joinedForOtherReaders'].map((kind, index) => ({ kind, text: 'what ' + kind + ' says', place: { file: 'model/tla/BikeHire.tla', line: index + 1 } }));
  const tab = openContract({ ...bikeHire, httpContract: { ...bikeHire.httpContract, faults } });
  assert.deepEqual(tab.contract.querySelector('.hc-faults').all('li').map((line) => line.textContent), [
    'what joinsUnservedCollection says model/tla/BikeHire.tla:1', 'what joinedForOtherReaders says model/tla/BikeHire.tla:2',
  ]);
});
