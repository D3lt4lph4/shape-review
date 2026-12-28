// The drawing of the whole state (full-state-layout.js) once boxes were moved by hand. The grid the layout routes
// its lines through no longer holds then, so a line that ends at a moved box, or that a moved box now stands on,
// is routed anew: by the shortest way with the fewest bends along the sides of the boxes, through none of them.
// Every other line stays as the layout drew it. A line that finds no such way is a plain elbow.
//
//   drawingWithMovedBoxes(drawing, links, movedPlaces) -> drawing with { left, top, width, height } around all of it
import { openPlaces } from './link-routes.js';
import { labelSizeOf } from './full-state-layout.js';

const CLEARANCE = 5, STUB = 12, SECOND_LANE = 10, SAME_COORDINATE = 4;
const BEND_COST = 24, SHARED_STRETCH_FACTOR = 5, SIDE_PORT_COST = 20, FAR_PORT_COST = 40, MIDDLE_PORT_COST = 8;
const ALONG_BOX = [0.22, 0.34, 0.5, 0.66, 0.78], SIDE_PORT_Y = 20;
const LABEL_STEP = 6, TAP_HEIGHT = 40, CROWDED_TAP_COST = 100, COVERED_LINE_COST = 50, UPRIGHT_COST = 15;
const Axis = Object.freeze({ None: 0, Level: 1, Upright: 2 });
const Side = Object.freeze({ Top: 'top', Bottom: 'bottom', Left: 'left', Right: 'right' });

const grown = (box, by) => ({ x: box.x - by, y: box.y - by, width: box.width + 2 * by, height: box.height + 2 * by });
const meet = (one, other) => one.x < other.x + other.width && other.x < one.x + one.width && one.y < other.y + other.height && other.y < one.y + one.height;
const rectOfStretch = ([x1, y1], [x2, y2]) => ({ x: Math.min(x1, x2), y: Math.min(y1, y2), width: Math.abs(x2 - x1), height: Math.abs(y2 - y1) });
const stretchesOf = (points) => points.slice(1).map((point, index) => [points[index], point]);
/** Whether a stretch goes through the inside of a rectangle. */
function goesThrough([from, to], rect) {
  return Math.min(from[0], to[0]) < rect.x + rect.width && Math.max(from[0], to[0]) > rect.x && Math.min(from[1], to[1]) < rect.y + rect.height && Math.max(from[1], to[1]) > rect.y;
}
function withoutPointsBetween(points) {
  return points.filter((point, index) => {
    const before = points[index - 1], after = points[index + 1];
    if (before && before[0] === point[0] && before[1] === point[1]) return false;
    return !before || !after || !((before[0] === point[0] && point[0] === after[0]) || (before[1] === point[1] && point[1] === after[1]));
  });
}

/** The places on the sides of a box where a line may end, each with the point a stub away from it. */
function portsOf(box, costs, alongBox) {
  const port = (side, x, y, dx, dy, cost) => ({ side, at: [x, y], stub: [x + dx * STUB, y + dy * STUB], axis: dx ? Axis.Level : Axis.Upright, cost });
  const sideY = Math.round(box.y + Math.min(SIDE_PORT_Y, box.height / 2));
  return alongBox.flatMap((part) => {
    const x = Math.round(box.x + box.width * part), middleCost = part === 0.5 ? costs.middle : 0;
    return [port(Side.Top, x, box.y, 0, -1, costs.top + middleCost), port(Side.Bottom, x, box.y + box.height, 0, 1, costs.bottom + middleCost)];
  }).concat([port(Side.Left, box.x, sideY, -1, 0, costs.side), port(Side.Right, box.x + box.width, sideY, 1, 0, costs.side)]);
}
const PortsOfLine = Object.freeze({
  holder: (box) => portsOf(box, { top: FAR_PORT_COST, bottom: 0, side: SIDE_PORT_COST, middle: 0 }, [0.5]),
  held: (box) => portsOf(box, { top: 0, bottom: FAR_PORT_COST, side: SIDE_PORT_COST, middle: 0 }, [0.5]),
  linked: (box) => portsOf(box, { top: 0, bottom: 0, side: 0, middle: MIDDLE_PORT_COST }, ALONG_BOX),
});

/** The stretches that drawn lines take up, asked for what a new one would run along of another group. */
function takenStretches() {
  const byLine = new Map();
  const lineKey = (isLevel, coordinate) => (isLevel ? 'level ' : 'upright ') + Math.round(coordinate / SAME_COORDINATE);
  const extent = ([from, to]) => {
    const isLevel = from[1] === to[1], along = isLevel ? 0 : 1;
    return { isLevel, coordinate: from[1 - along], start: Math.min(from[along], to[along]), end: Math.max(from[along], to[along]) };
  };
  return {
    add(points, group) {
      stretchesOf(points).forEach((stretch) => {
        const taken = extent(stretch), key = lineKey(taken.isLevel, taken.coordinate);
        if (!byLine.has(key)) byLine.set(key, []);
        byLine.get(key).push({ ...taken, group });
      });
    },
    sharedLength(stretch, group) {
      const wanted = extent(stretch);
      let length = 0;
      for (const shift of [-SAME_COORDINATE, 0, SAME_COORDINATE]) {
        for (const taken of byLine.get(lineKey(wanted.isLevel, wanted.coordinate + shift)) || []) {
          if (taken.group !== group && Math.abs(taken.coordinate - wanted.coordinate) < SAME_COORDINATE) length += Math.max(0, Math.min(taken.end, wanted.end) - Math.max(taken.start, wanted.start));
        }
      }
      return length;
    },
  };
}

/** The coordinates a way may turn at: those of the ports, and two lanes beside every side of every box. */
function turningCoordinates(ofPorts, ofSides) {
  const found = [...new Set(ofPorts)];
  ofSides.forEach((coordinate) => { if (!found.some((other) => Math.abs(other - coordinate) < SAME_COORDINATE)) found.push(coordinate); });
  return found.sort((one, other) => one - other);
}

/** The points of the cheapest way from one of the start ports to one of the end ports, or null. */
function cleanWay(startPorts, endPorts, boxes, obstacles, taken, group) {
  const isFree = (port) => !boxes.some((box) => goesThrough([port.at, port.stub], box));
  const starts = startPorts.filter(isFree), ends = endPorts.filter(isFree), ports = starts.concat(ends);
  const xs = turningCoordinates(ports.map((port) => port.stub[0]), boxes.flatMap((box) => [box.x - STUB, box.x + box.width + STUB, box.x - STUB - SECOND_LANE, box.x + box.width + STUB + SECOND_LANE]));
  const ys = turningCoordinates(ports.map((port) => port.stub[1]), boxes.flatMap((box) => [box.y - STUB, box.y + box.height + STUB, box.y - STUB - SECOND_LANE, box.y + box.height + STUB + SECOND_LANE]));
  const nodeOf = (point) => ({ column: xs.indexOf(point[0]), row: ys.indexOf(point[1]) });
  const keyOf = (column, row) => column * ys.length + row;
  const endsAt = new Map();
  ends.forEach((port) => {
    const { column, row } = nodeOf(port.stub), key = keyOf(column, row);
    if (!obstacles.some((obstacle) => goesThrough([port.stub, port.stub], obstacle)) && (!endsAt.has(key) || endsAt.get(key).cost > port.cost)) endsAt.set(key, port);
  });
  const stretchCost = (from, to) => Math.abs(to[0] - from[0]) + Math.abs(to[1] - from[1]) + SHARED_STRETCH_FACTOR * taken.sharedLength([from, to], group);
  const open = openPlaces(), settled = new Set();
  starts.forEach((port) => {
    if (obstacles.some((obstacle) => goesThrough([port.stub, port.stub], obstacle))) return;
    open.add({ ...nodeOf(port.stub), axis: port.axis, cost: port.cost + stretchCost(port.at, port.stub), start: port, before: null });
  });
  for (let at = open.takeCheapest(); at; at = open.takeCheapest()) {
    if (at.end) {
      const points = [];
      for (let step = at.before; step; step = step.before) points.unshift([xs[step.column], ys[step.row]]);
      return withoutPointsBetween([at.start.at, ...points, at.end.at]);
    }
    const state = keyOf(at.column, at.row) * 3 + at.axis;
    if (settled.has(state)) continue;
    settled.add(state);
    const end = endsAt.get(keyOf(at.column, at.row));
    if (end) open.add({ ...at, end, before: at, cost: at.cost + end.cost + (at.axis === end.axis ? 0 : BEND_COST) + stretchCost(end.stub, end.at) });
    for (const [columns, rows, axis] of [[-1, 0, Axis.Level], [1, 0, Axis.Level], [0, -1, Axis.Upright], [0, 1, Axis.Upright]]) {
      const column = at.column + columns, row = at.row + rows;
      if (column < 0 || row < 0 || column >= xs.length || row >= ys.length || settled.has(keyOf(column, row) * 3 + axis)) continue;
      const from = [xs[at.column], ys[at.row]], to = [xs[column], ys[row]];
      if (obstacles.some((obstacle) => goesThrough([from, to], obstacle))) continue;
      open.add({ column, row, axis, start: at.start, before: at, cost: at.cost + stretchCost(from, to) + (at.axis === axis ? 0 : BEND_COST) });
    }
  }
  return null;
}

/** Down or up from one box, across, and into the other: what is drawn when no way goes around the boxes. */
function elbow(holder, held) {
  const startX = Math.round(holder.x + holder.width / 2), endX = Math.round(held.x + held.width / 2), isBelow = held.y >= holder.y;
  const startY = isBelow ? holder.y + holder.height : holder.y, endY = isBelow ? held.y : held.y + held.height, middleY = Math.round((startY + endY) / 2);
  return [[startX, startY], [startX, middleY], [endX, middleY], [endX, endY]];
}

/** The place for a name on a line: clear of boxes and of other names, else the middle of its longest stretch. */
function placeOfLabel(points, size, boxes, labels, otherLines) {
  const stretches = stretchesOf(points);
  let best = null;
  stretches.forEach(([from, to]) => {
    const isLevel = from[1] === to[1], along = isLevel ? 0 : 1, start = Math.min(from[along], to[along]), end = Math.max(from[along], to[along]);
    for (let at = start + LABEL_STEP; at < end; at += LABEL_STEP) {
      const label = { x: (isLevel ? at : from[0]) - size.width / 2, y: (isLevel ? from[1] : at) - size.height / 2, width: size.width, height: size.height };
      if (boxes.some((box) => meet(label, box)) || labels.some((other) => meet(label, other))) continue;
      const tapArea = { ...label, y: label.y - (TAP_HEIGHT - label.height) / 2, height: TAP_HEIGHT };
      const cost = (boxes.some((box) => meet(tapArea, box)) || labels.some((other) => meet(tapArea, other)) ? CROWDED_TAP_COST : 0)
        + COVERED_LINE_COST * otherLines.filter((line) => stretchesOf(line).some((stretch) => goesThrough(stretch, label))).length
        + (isLevel ? 0 : UPRIGHT_COST) + Math.abs(at - (start + end) / 2) * 0.05 - Math.min(end - start, size.width) * 0.1;
      if (!best || cost < best.cost) best = { cost, label };
    }
  });
  if (best) return best.label;
  const length = ([from, to]) => Math.abs(to[0] - from[0]) + Math.abs(to[1] - from[1]);
  const [from, to] = stretches.reduce((longest, stretch) => (length(stretch) > length(longest) ? stretch : longest));
  return { x: (from[0] + to[0]) / 2 - size.width / 2, y: (from[1] + to[1]) / 2 - size.height / 2, width: size.width, height: size.height };
}

/** How many of a part its holder has, beside the end of the line that was routed anew. */
function multiplicityAtEnd(text, points) {
  const [x, y] = points.at(-1), [beforeX, beforeY] = points.at(-2);
  if (x === beforeX) return { text, x: x - 5, y: y - Math.sign(y - beforeY) * 10, isCentred: false };
  // Over the line, or under it where the line comes to this stretch from above.
  const isFromAbove = points.length > 2 && points.at(-3)[1] < y;
  return { text, x: x - Math.sign(x - beforeX) * 14, y: isFromAbove ? y + 9 : y - 9, isCentred: true };
}

function extentOf(boxes, blocks, lines, labels) {
  const rects = boxes.concat(blocks, labels, lines.flatMap(stretchesOf).map(([from, to]) => rectOfStretch(from, to)));
  const left = Math.min(0, ...rects.map((rect) => rect.x)), top = Math.min(0, ...rects.map((rect) => rect.y));
  return { left, top, width: Math.max(...rects.map((rect) => rect.x + rect.width)) - left, height: Math.max(...rects.map((rect) => rect.y + rect.height)) - top };
}

function drawingWithMovedBoxes(drawing, links, movedPlaces) {
  const boxes = movedPlaces.applyTo(drawing.boxes), movedBoxes = boxes.filter((box) => box.isMoved);
  if (!movedBoxes.length) return { ...drawing, left: 0, top: 0, lineWithoutCleanWayCount: 0 };
  const boxById = new Map(boxes.map((box) => [box.id, box])), obstacles = boxes.map((box) => grown(box, CLEARANCE));
  const isMoved = (boxId) => boxById.get(boxId).isMoved;
  const isStoodOn = (points) => movedBoxes.some((box) => stretchesOf(points).some((stretch) => goesThrough(stretch, grown(box, 2))));
  const holdsAnew = drawing.holds.map((line) => isMoved(line.from) || isMoved(line.to) || isStoodOn(line.points));
  const arrowsAnew = drawing.arrows.map((arrow, index) => isMoved(links[index].holder) || isMoved(links[index].target) || isStoodOn(arrow.points) || movedBoxes.some((box) => meet(box, arrow.label)));
  const holdsGroup = (line) => 'holds from ' + line.from, linkGroup = (link) => link.kind + ' to ' + link.target;
  const taken = takenStretches();
  drawing.holds.forEach((line, index) => { if (!holdsAnew[index]) taken.add(line.points, holdsGroup(line)); });
  drawing.arrows.forEach((arrow, index) => { if (!arrowsAnew[index]) taken.add(arrow.points, linkGroup(links[index])); });

  let lineWithoutCleanWayCount = 0;
  function route(holderId, heldId, startPorts, endPorts, group) {
    const way = holderId === heldId
      ? cleanWay(startPorts.filter((port) => port.side === Side.Top), endPorts.filter((port) => port.side === Side.Right), boxes, obstacles, taken, group)
      : cleanWay(startPorts, endPorts, boxes, obstacles, taken, group);
    if (!way) lineWithoutCleanWayCount += 1;
    const points = way || elbow(boxById.get(holderId), boxById.get(heldId));
    taken.add(points, group);
    return points;
  }
  const holds = drawing.holds.map((line, index) => {
    if (!holdsAnew[index]) return line;
    const points = route(line.from, line.to, PortsOfLine.holder(boxById.get(line.from)), PortsOfLine.held(boxById.get(line.to)), holdsGroup(line));
    return { ...line, points, multiplicity: line.multiplicity && multiplicityAtEnd(line.multiplicity.text, points) };
  });
  const arrowPoints = drawing.arrows.map((arrow, index) => {
    if (!arrowsAnew[index]) return arrow.points;
    const link = links[index];
    return route(link.holder, link.target, PortsOfLine.linked(boxById.get(link.holder)), PortsOfLine.linked(boxById.get(link.target)), linkGroup(link));
  });
  const labels = drawing.arrows.filter((arrow, index) => !arrowsAnew[index]).map((arrow) => arrow.label);
  const allLines = holds.map((line) => line.points).concat(arrowPoints);
  const arrows = drawing.arrows.map((arrow, index) => {
    if (!arrowsAnew[index]) return arrow;
    const label = placeOfLabel(arrowPoints[index], labelSizeOf(links[index].label), boxes, labels, allLines.filter((line) => line !== arrowPoints[index]));
    labels.push(label);
    return { points: arrowPoints[index], label };
  });
  return { ...drawing, ...extentOf(boxes, drawing.blocks, allLines, labels), boxes, holds, arrows, lineWithoutCleanWayCount };
}
export { drawingWithMovedBoxes };
