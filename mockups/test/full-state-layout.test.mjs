// Where everything stands in the picture of the whole state: node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs'; import path from 'node:path'; import { fileURLToPath } from 'node:url';
import { arrangeFullState, placeFullState } from '../full-state-layout.js';
import { LinkKind, linksBetweenParts } from '../links-between-parts.js';
import { partsUnderVariable } from '../variable-parts.js';

const PHONE_WIDTH = 380, COMPUTER_WIDTH = 960, CLOSED_HEIGHT = 42, OPENED_HEIGHT = 260, SMALLEST_TAP = 40;
const WIDTHS = [PHONE_WIDTH, COMPUTER_WIDTH];
const NOTHING_OPENED = new Set();

const holding = (id, ...partsUnder) => ({ id, multiplicity: null, partsUnder });
const many = (boxTree) => ({ ...boxTree, multiplicity: '*' });
const refersTo = (holder, target, label) => ({ kind: LinkKind.Reference, holder, target, label });
const matches = (holder, target, label) => ({ kind: LinkKind.Match, holder, target, label });
/** Four variables of 11, 7, 2 and 1 parts, as the first real model has, with its references and its matches. */
const floorVariables = [
  holding('floorConfiguration', holding('FloorConfiguration', holding('GitlabScope'), many(holding('Factory')),
    many(holding('Line', holding('LineOnly'), many(holding('Step')), holding('Storage'), many(holding('ParkedTank')), many(holding('Exit')))), many(holding('Check')), many(holding('Client')))),
  holding('syncedFloor', holding('SyncedFloor', many(holding('WorkItem', holding('Iteration'))), many(holding('LabelChange')), many(holding('MergeRequest')), many(holding('Feature')), many(holding('FeatureMembership')))),
  holding('lastReadings', many(holding('LastReading', holding('GitlabScopePart')))),
  holding('syncRuns', many(holding('SyncRun'))),
];
const floorReferences = [
  refersTo('Line', 'Factory', 'factoryName'), refersTo('Line', 'Line', 'feeds 0..1'), refersTo('Check', 'Line', 'appliesTo 0..1'), refersTo('LineOnly', 'Client', 'client 0..1'),
  refersTo('LabelChange', 'WorkItem', 'workItemId'), refersTo('MergeRequest', 'WorkItem', 'workItemId 0..1'), refersTo('FeatureMembership', 'WorkItem', 'workItemId'), refersTo('FeatureMembership', 'Feature', 'featureId'),
];
const floorLinks = floorReferences.concat([
  matches('LineOnly', 'WorkItem', 'byEmail ~ createdByEmail'), matches('Step', 'WorkItem', 'label ~ labels'), matches('Storage', 'WorkItem', 'label ~ labels'), matches('ParkedTank', 'WorkItem', 'label ~ labels'),
  matches('Exit', 'WorkItem', 'label ~ labels'), matches('Line', 'WorkItem', 'mainLabel ~ labels'), matches('Client', 'WorkItem', 'label ~ labels'), matches('Client', 'WorkItem', 'projects ~ projectPath'),
  matches('LabelChange', 'Step', 'label ~ label'), matches('LabelChange', 'Storage', 'label ~ label'), matches('FloorConfiguration', 'Line', 'mainLabelPriority ~ mainLabel'), matches('FloorConfiguration', 'Factory', 'oreFactoryName ~ name'),
]);
function draw(variableTrees, links, width, openedIds = NOTHING_OPENED) {
  const arrangement = arrangeFullState(variableTrees, width, openedIds);
  const boxHeights = new Map(arrangement.cells.map(({ id }) => [id, openedIds.has(id) ? OPENED_HEIGHT : CLOSED_HEIGHT]));
  return placeFullState(arrangement, boxHeights, links);
}
const boxOf = (drawing, id) => drawing.boxes.find((box) => box.id === id);
const meet = (one, other) => one.x < other.x + other.width && other.x < one.x + one.width && one.y < other.y + other.height && other.y < one.y + one.height;
/** Whether a line of [x, y] points, each stretch along one axis, goes through the inside of a box. */
function goesThrough(points, box) {
  return points.slice(1).some(([x2, y2], index) => {
    const [x1, y1] = points[index];
    return Math.min(x1, x2) < box.x + box.width && Math.max(x1, x2) > box.x && Math.min(y1, y2) < box.y + box.height && Math.max(y1, y2) > box.y;
  });
}
const rowsOf = (boxes) => boxes.reduce((rows, box) => rows.set(box.y, (rows.get(box.y) || 0) + 1), new Map());

test('no box covers another', () => {
  WIDTHS.forEach((width) => {
    const { boxes } = draw(floorVariables, floorLinks, width);
    boxes.forEach((box, index) => boxes.slice(index + 1).forEach((other) => assert.ok(!meet(box, other), box.id + ' and ' + other.id)));
  });
});

test('every box stands once in the picture', () => {
  const ids = draw(floorVariables, floorLinks, PHONE_WIDTH).boxes.map((box) => box.id);
  assert.equal(new Set(ids).size, ids.length); assert.equal(ids.length, 25);
});

test('a phone shows two boxes in a row and a computer five', () => {
  const mostInRow = (width) => Math.max(...rowsOf(draw(floorVariables, floorLinks, width).boxes).values());
  assert.equal(mostInRow(PHONE_WIDTH), 2); assert.equal(mostInRow(COMPUTER_WIDTH), 5);
});

test('the picture is no wider than the room it is given', () => {
  WIDTHS.forEach((width) => assert.ok(draw(floorVariables, floorLinks, width).width <= width));
});

test('the root part stands beside its variable', () => {
  const drawing = draw(floorVariables, floorLinks, PHONE_WIDTH);
  assert.equal(boxOf(drawing, 'SyncRun').y, boxOf(drawing, 'syncRuns').y);
});

test('the parts a box holds stand under it', () => {
  const drawing = draw(floorVariables, floorLinks, PHONE_WIDTH);
  ['LineOnly', 'Step', 'Storage', 'ParkedTank', 'Exit'].forEach((id) => assert.ok(boxOf(drawing, id).y > boxOf(drawing, 'Line').y + CLOSED_HEIGHT));
});

test('the blocks of a phone stand one under the other', () => {
  const { blocks } = draw(floorVariables, floorLinks, PHONE_WIDTH);
  blocks.slice(1).forEach((block, index) => assert.ok(block.y >= blocks[index].y + blocks[index].height));
});

test('two small blocks share a row where there is room', () => {
  const { blocks } = draw(floorVariables, floorLinks, COMPUTER_WIDTH), blockOf = (id) => blocks.find((block) => block.id === id);
  assert.equal(blockOf('lastReadings').y, blockOf('syncRuns').y);
});

test('a larger block is the wider one', () => {
  const { blocks } = draw(floorVariables, floorLinks, COMPUTER_WIDTH), widthOf = (id) => blocks.find((block) => block.id === id).width;
  assert.ok(widthOf('floorConfiguration') > widthOf('syncedFloor'));
});

test('no line or arrow goes through a box', () => {
  WIDTHS.forEach((width) => {
    const { boxes, holds, arrows } = draw(floorVariables, floorLinks, width);
    holds.concat(arrows).forEach((line) => boxes.forEach((box) => assert.ok(!goesThrough(line.points, box), box.id + ' ' + JSON.stringify(line.points))));
  });
});

test('an arrow goes from the box of its holder to the box it refers to', () => {
  const drawing = draw(floorVariables, floorLinks, COMPUTER_WIDTH);
  const touches = ([x, y], box) => x > box.x && x < box.x + box.width && (y === box.y || y === box.y + box.height);
  drawing.arrows.forEach(({ points }, index) => {
    assert.ok(touches(points[0], boxOf(drawing, floorLinks[index].holder))); assert.ok(touches(points.at(-1), boxOf(drawing, floorLinks[index].target)));
  });
});

test('the name of an arrow covers neither a box nor another name', () => {
  WIDTHS.forEach((width) => {
    const { boxes, arrows } = draw(floorVariables, floorLinks, width), labels = arrows.map((arrow) => arrow.label);
    labels.forEach((label, index) => boxes.concat(labels.slice(index + 1)).forEach((other) => assert.ok(!meet(label, other), floorLinks[index].label)));
  });
});

test('a finger finds each name without touching a box or another name', () => {
  const tapArea = (label) => ({ ...label, y: label.y + label.height / 2 - SMALLEST_TAP / 2, height: SMALLEST_TAP });
  WIDTHS.forEach((width) => {
    const { boxes, arrows } = draw(floorVariables, floorLinks, width), areas = arrows.map((arrow) => tapArea(arrow.label));
    areas.forEach((area, index) => boxes.concat(areas.slice(index + 1)).forEach((other) => assert.ok(!meet(area, other), floorLinks[index].label)));
  });
});

test('arrows to different parts, or of another kind, never lie over each other', () => {
  const { arrows } = draw(floorVariables, floorLinks, COMPUTER_WIDTH);
  const stretches = arrows.flatMap(({ points }, index) => points.slice(1).map((point, at) => ({ target: floorLinks[index].kind + ' to ' + floorLinks[index].target, x1: Math.min(point[0], points[at][0]), x2: Math.max(point[0], points[at][0]), y1: Math.min(point[1], points[at][1]), y2: Math.max(point[1], points[at][1]) })));
  stretches.forEach((one) => stretches.filter((other) => other.target !== one.target).forEach((other) => {
    const sharesColumn = one.x1 === one.x2 && other.x1 === other.x2 && one.x1 === other.x1 && one.y1 < other.y2 && other.y1 < one.y2;
    const sharesRow = one.y1 === one.y2 && other.y1 === other.y2 && one.y1 === other.y1 && one.x1 < other.x2 && other.x1 < one.x2;
    assert.ok(!sharesColumn && !sharesRow, one.target + ' and ' + other.target);
  }));
});

test('a box that is opened stays in its row and column', () => {
  const closed = arrangeFullState(floorVariables, PHONE_WIDTH, NOTHING_OPENED), opened = arrangeFullState(floorVariables, PHONE_WIDTH, new Set(['Line']));
  assert.deepEqual(opened.cells, closed.cells);
});

test('the boxes under an opened one make room for its fields', () => {
  const opened = draw(floorVariables, floorLinks, PHONE_WIDTH, new Set(['Line'])), line = boxOf(opened, 'Line');
  assert.equal(line.height, OPENED_HEIGHT); assert.ok(boxOf(opened, 'LineOnly').y > line.y + OPENED_HEIGHT);
});

test('a computer still shows the full width with one box opened', () => {
  assert.ok(draw(floorVariables, floorLinks, COMPUTER_WIDTH, new Set(['Line'])).width <= COMPUTER_WIDTH);
});

test('the same model always gives the same picture', () => {
  assert.deepEqual(draw(floorVariables, floorLinks, COMPUTER_WIDTH), draw(floorVariables, floorLinks, COMPUTER_WIDTH));
});

test('a variable without parts is a box of its own', () => {
  const { boxes, holds } = draw([holding('ore'), holding('workItemsOfLine')], [], PHONE_WIDTH);
  assert.deepEqual(boxes.map((box) => box.id), ['ore', 'workItemsOfLine']); assert.deepEqual(holds, []);
});

test('two parts that each hold parts stand beside each other, each over its own', () => {
  const drawing = draw([holding('shop', holding('Shop', holding('Order', holding('OrderLine')), holding('Customer', holding('Address'))))], [], COMPUTER_WIDTH);
  assert.equal(boxOf(drawing, 'Order').y, boxOf(drawing, 'Customer').y);
  assert.equal(boxOf(drawing, 'OrderLine').x, boxOf(drawing, 'Order').x); assert.equal(boxOf(drawing, 'Address').x, boxOf(drawing, 'Customer').x);
});

// ---- references from one variable to another (fixtures/references-across-variables.json) ----
const shop = JSON.parse(fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), 'fixtures', 'references-across-variables.json'), 'utf8'));
const shopNodesById = Object.fromEntries(shop.nodes.map((node) => [node.id, node]));
function shopTrees() {
  const drawnPartIds = new Set();
  const treeOf = (held, holderId) => ({ id: held.isDrawnAbove ? holderId + ' > ' + held.part.id : held.part.id, multiplicity: null, partsUnder: held.partsUnder.map((under) => treeOf(under, held.part.id)) });
  return shop.nodes.filter((node) => node.kind === 'variable').map((variable) => holding(variable.id, ...partsUnderVariable(variable, shopNodesById, drawnPartIds).map((held) => treeOf(held, variable.id))));
}
const shopPartIds = new Set(shop.nodes.filter((node) => node.kind === 'part').map((node) => node.id));
const shopLinks = linksBetweenParts(shopPartIds, shopNodesById, shop.matches);

test('a reference to a part of another variable is drawn from block to block', () => {
  WIDTHS.forEach((width) => {
    const drawing = draw(shopTrees(), shopLinks, width), blockAround = ([x, y]) => drawing.blocks.find((block) => x >= block.x && x <= block.x + block.width && y >= block.y && y <= block.y + block.height).id;
    const { points } = drawing.arrows[shopLinks.findIndex((link) => link.label === 'customerKey 0..1')];
    assert.equal(blockAround(points[0]), 'variable:Shop/orders'); assert.equal(blockAround(points.at(-1)), 'variable:Shop/customers');
  });
});

test('an arrow from block to block goes around the boxes between them', () => {
  WIDTHS.forEach((width) => {
    const { boxes, arrows } = draw(shopTrees(), shopLinks, width);
    arrows.forEach((arrow) => boxes.forEach((box) => assert.ok(!goesThrough(arrow.points, box), box.id)));
  });
});

test('a match between parts of two variables is drawn from block to block', () => {
  WIDTHS.forEach((width) => {
    const drawing = draw(shopTrees(), shopLinks, width), blockAround = ([x, y]) => drawing.blocks.find((block) => x >= block.x && x <= block.x + block.width && y >= block.y && y <= block.y + block.height).id;
    const { points } = drawing.arrows[shopLinks.findIndex((link) => link.kind === LinkKind.Match)];
    assert.deepEqual([blockAround(points[0]), blockAround(points.at(-1))].sort(), ['variable:Shop/catalogue', 'variable:Shop/orders']);
  });
});
