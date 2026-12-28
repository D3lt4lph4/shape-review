// The boxes of the whole state moved by hand, and the lines routed to them: node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { movedBoxPlaces } from '../moved-box-places.js';
import { drawingWithMovedBoxes } from '../lines-around-moved-boxes.js';
import { arrangeFullState, placeFullState } from '../full-state-layout.js';
import { LinkKind } from '../links-between-parts.js';

const holding = (id, ...partsUnder) => ({ id, multiplicity: null, partsUnder });
const many = (boxTree) => ({ ...boxTree, multiplicity: '*' });
const variableTrees = [
  holding('floor', holding('Floor', many(holding('Factory')), many(holding('Line', many(holding('Step')), holding('Storage'))), many(holding('Client')))),
  holding('synced', holding('Synced', many(holding('WorkItem', holding('Iteration'))), many(holding('Change')))),
];
const links = [
  { kind: LinkKind.Reference, holder: 'Line', target: 'Factory', label: 'factoryName' },
  { kind: LinkKind.Reference, holder: 'Line', target: 'Line', label: 'feeds 0..1' },
  { kind: LinkKind.Reference, holder: 'Change', target: 'WorkItem', label: 'workItemId' },
  { kind: LinkKind.Match, holder: 'Step', target: 'WorkItem', label: 'label ~ labels' },
  { kind: LinkKind.Match, holder: 'Client', target: 'WorkItem', label: 'label ~ labels' },
];
function computed(width, tallId = null) {
  const arrangement = arrangeFullState(variableTrees, width, new Set());
  return placeFullState(arrangement, new Map(arrangement.cells.map(({ id }) => [id, id === tallId ? 260 : 42])), links);
}
const boxOf = (drawing, id) => drawing.boxes.find((box) => box.id === id);
const goesThrough = (points, box) => points.slice(1).some(([x2, y2], index) => {
  const [x1, y1] = points[index];
  return Math.min(x1, x2) < box.x + box.width && Math.max(x1, x2) > box.x && Math.min(y1, y2) < box.y + box.height && Math.max(y1, y2) > box.y;
});
const touches = ([x, y], box) => (x >= box.x && x <= box.x + box.width && (y === box.y || y === box.y + box.height)) || (y >= box.y && y <= box.y + box.height && (x === box.x || x === box.x + box.width));
const movedFrom = (drawing, id, dx, dy) => { const places = movedBoxPlaces(), box = boxOf(drawing, id); places.moveTo(id, box.x + dx, box.y + dy); return places; };

test('a box moved by hand keeps its place in every drawing until forgotten', () => {
  const places = movedBoxPlaces();
  places.moveTo('Line', 500, 40);
  [380, 960].forEach((width) => assert.deepEqual([boxOf({ boxes: places.applyTo(computed(width).boxes) }, 'Line')].map(({ x, y }) => [x, y]), [[500, 40]]));
  places.forgetAll();
  assert.equal(places.hasAny(), false);
  assert.deepEqual(places.applyTo(computed(960).boxes), computed(960).boxes);
});

test('with no box moved the drawing is the one worked out', () => {
  const drawing = drawingWithMovedBoxes(computed(960), links, movedBoxPlaces());
  assert.deepEqual([drawing.boxes, drawing.holds, drawing.arrows], [computed(960).boxes, computed(960).holds, computed(960).arrows]);
});

test('the lines of a moved box end at it, and no line goes through a box', () => {
  [[380, 'WorkItem', 0, 300], [960, 'WorkItem', 220, 260], [960, 'Line', -90, 330], [380, 'Factory', 60, 420]].forEach(([width, id, dx, dy]) => {
    const before = computed(width), drawing = drawingWithMovedBoxes(before, links, movedFrom(before, id, dx, dy));
    assert.equal(boxOf(drawing, id).x, boxOf(before, id).x + dx);
    assert.equal(drawing.lineWithoutCleanWayCount, 0, id);
    drawing.holds.forEach((line) => { assert.ok(touches(line.points[0], boxOf(drawing, line.from)), id + ' from ' + line.from); assert.ok(touches(line.points.at(-1), boxOf(drawing, line.to)), id + ' to ' + line.to); });
    drawing.arrows.forEach(({ points }, index) => { assert.ok(touches(points[0], boxOf(drawing, links[index].holder)), id + ' ' + links[index].label); assert.ok(touches(points.at(-1), boxOf(drawing, links[index].target)), id + ' ' + links[index].label); });
    drawing.holds.concat(drawing.arrows).forEach((line) => drawing.boxes.forEach((box) => assert.ok(!goesThrough(line.points, box), id + ' through ' + box.id + ' ' + JSON.stringify(line.points))));
  });
});

test('a box dragged past the edge is inside the extent of the picture', () => {
  const before = computed(380), drawing = drawingWithMovedBoxes(before, links, movedFrom(before, 'Client', -600, -200));
  assert.ok(drawing.left <= boxOf(drawing, 'Client').x && drawing.top <= boxOf(drawing, 'Client').y);
});

test('a box dropped on another still has lines, as plain elbows where there is no way around', () => {
  const before = computed(960, 'WorkItem'), places = movedBoxPlaces(), tall = boxOf(before, 'WorkItem');
  tall.width = 400;     // wide enough to have another box wholly inside it
  places.moveTo('Factory', tall.x + 100, tall.y + 100);
  const drawing = drawingWithMovedBoxes(before, links, places);
  assert.ok(drawing.lineWithoutCleanWayCount > 0);
  assert.equal(drawing.arrows.length, links.length);
  assert.ok(drawing.holds.concat(drawing.arrows).every((line) => line.points.length >= 2));
});
