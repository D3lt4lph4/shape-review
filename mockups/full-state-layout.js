// The drawing of everything one model keeps (mode Full of the Model tab): where each box, line, arrow and
// name stands. Two steps, since the page can only tell the height of a box once it knows its width:
//   const arrangement = arrangeFullState(variableTrees, availableWidth, openedIds)   // the cells, and the width of a box
//   const drawing = placeFullState(arrangement, boxHeights, links)                   // openedIds: a Set, boxHeights: a Map
//
// `variableTrees` are described in full-state-cells.js; a link is { kind, holder, target, label }, the ids of two
// boxes and the text on its arrow (links-between-parts.js). The arrow of a match is a line without a head. The same
// arguments always give the same drawing.
import { cellsOfFullState } from './full-state-cells.js';
import { routesOfLinks, Side } from './link-routes.js';
import { placesOfLabels } from './link-labels.js';

const SMALLEST_BOX_WIDTH = 140, LARGEST_BOX_WIDTH = 180, OPENED_BOX_WIDTH = 212, FEWEST_COLUMNS = 2;
// From left to right between two columns: lanes for arrows and for the line down to the next rows of parts.
const FIRST_COLUMN_LANE = 7, COLUMN_LANE_GAP = 10, INNER_COLUMN_LANES = 3, OUTER_COLUMN_LANES = 2;
// From top to bottom between two rows: lanes for arrows with their names, then the line to the parts under it.
const TAP_HEIGHT = 40, LANE_HEIGHT = 18, SPACE_OVER_FIRST_LANE = TAP_HEIGHT / 2 + 1, SPACE_UNDER_LAST_LANE = 9;
const HOLDS_LINE_HEIGHT = 24, BUS_ABOVE_ROW = 21, SPACE_BETWEEN_BLOCKS = 26, SMALLEST_ROW_GAP = 32, SPACE_AT_EDGE = 10;
const ROOT_LINK_Y = 20;     // from the top of a box: beside its name
// Where an arrow may touch a box, as parts of its width; the middle is for the lines that say "holds".
const PORTS = [0.1, 0.22, 0.34, 0.66, 0.78, 0.9];
const LETTER_WIDTH = 6.7, SPACE_BESIDE_LABEL = 5, SPACE_BESIDE_MULTIPLICITY = 5;
const BLOCK_EDGE = 7, SPACE_UNDER_BLOCK = 9;
const LANES_AT_FIRST = 6, LANES_MORE = 4, MOST_ATTEMPTS = 9, ATTEMPTS_PER_WIDTH = 3;

/** The room a name takes on its line. */
function labelSizeOf(label) { return { width: Math.ceil(label.length * LETTER_WIDTH + 2 * SPACE_BESIDE_LABEL), height: LANE_HEIGHT }; }
function columnGapWidth(laneCount) { return 2 * FIRST_COLUMN_LANE + (laneCount - 1) * COLUMN_LANE_GAP; }
function pictureWidth(columnCount, boxWidth) { return 2 * columnGapWidth(OUTER_COLUMN_LANES) + columnCount * boxWidth + (columnCount - 1) * columnGapWidth(INNER_COLUMN_LANES); }

/**
 * As many columns as the width takes, and boxes as wide as those columns leave room for. A box that shows its
 * fields widens its column; it never moves to another cell for being opened.
 */
function arrangeFullState(variableTrees, availableWidth, openedIds) {
  let columnCount = FEWEST_COLUMNS;
  while (pictureWidth(columnCount + 1, SMALLEST_BOX_WIDTH) <= availableWidth) columnCount += 1;
  const grid = cellsOfFullState(variableTrees, columnCount);
  const openedColumns = new Set(grid.cells.filter((cell) => openedIds.has(cell.id)).map((cell) => cell.column)), closedColumnCount = Math.max(1, grid.columnCount - openedColumns.size);
  const widthLeft = availableWidth - pictureWidth(grid.columnCount, 0) - openedColumns.size * OPENED_BOX_WIDTH;
  const boxWidth = Math.floor(Math.max(SMALLEST_BOX_WIDTH, Math.min(LARGEST_BOX_WIDTH, widthLeft / closedColumnCount)));
  return { ...grid, variableTrees, openedColumns, boxWidth, openedBoxWidth: OPENED_BOX_WIDTH };
}

/** The columns from left to right: their boxes, and the stops where an arrow may go up or down. */
function placeColumns({ openedColumns, columnCount, boxWidth, openedBoxWidth }, laneCountMore) {
  const columns = [], stops = [], lanesOfColumnGap = [];
  let x = 0;
  for (let column = 0; column <= columnCount; column++) {
    const isOuter = column === 0 || column === columnCount, laneCount = (isOuter ? OUTER_COLUMN_LANES : INNER_COLUMN_LANES) + laneCountMore;
    lanesOfColumnGap.push([]);
    for (let lane = 0; lane < laneCount; lane++) {
      lanesOfColumnGap[column].push(x + FIRST_COLUMN_LANE + lane * COLUMN_LANE_GAP);
      stops.push({ x: x + FIRST_COLUMN_LANE + lane * COLUMN_LANE_GAP, columnGap: column });
    }
    x += columnGapWidth(laneCount);
    if (column === columnCount) break;
    const width = openedColumns.has(column) ? openedBoxWidth : boxWidth;
    columns.push({ left: x, width, middle: x + width / 2 });
    PORTS.forEach((part) => stops.push({ x: x + width * part, column }));
    x += width;
  }
  return { columns, stops, lanesOfColumnGap, width: x };
}

/** Every box with the parts it holds, the deepest first, and whether its only part stands beside it. */
function holdersOf(variableTrees, cellOfBox) {
  const holders = [];
  function visit(boxTree) {
    boxTree.partsUnder.forEach(visit);
    if (!boxTree.partsUnder.length) return;
    const cell = cellOfBox.get(boxTree.id), firstHeld = cellOfBox.get(boxTree.partsUnder[0].id);
    holders.push({ cell, partsHeld: boxTree.partsUnder.map((held) => ({ cell: cellOfBox.get(held.id), multiplicity: held.multiplicity })), hasRootBeside: firstHeld.row === cell.row });
  }
  variableTrees.forEach(visit);
  return holders;
}

/** The lines that say "holds": as what an arrow meets on its way, and as what is drawn from each box to a part. */
function linesOfHolders(holders, { columns, lanesOfColumnGap }) {
  const holdsLines = { trunks: [], buses: [], rails: [], rootLinks: [], multiplicities: [] }, holdsLinks = [];
  holders.forEach(({ cell, partsHeld, hasRootBeside }) => {
    if (hasRootBeside) {
      holdsLines.rootLinks.push({ row: cell.row, columnGap: cell.column + 1 });
      holdsLinks.push({ from: cell, to: partsHeld[0].cell, isBeside: true, multiplicity: partsHeld[0].multiplicity });
      return;
    }
    const firstGap = cell.row + 1, trunkX = columns[cell.column].middle, gaps = [...new Set(partsHeld.map((held) => held.cell.row))].sort((one, other) => one - other);
    holdsLines.trunks.push({ gap: firstGap, x: trunkX });
    let railX = null;
    if (gaps.length > 1) {
      const lanes = lanesOfColumnGap[Math.min(cell.column, ...partsHeld.map((held) => held.cell.column))], lastGap = gaps.at(-1);
      railX = [...lanes].reverse().find((x) => !holdsLines.rails.some((rail) => rail.x === x && rail.firstGap <= lastGap && firstGap <= rail.lastGap)) ?? lanes[0];
      holdsLines.rails.push({ x: railX, firstGap, lastGap });
    }
    gaps.forEach((gap) => {
      const ends = partsHeld.filter((held) => held.cell.row === gap).map((held) => columns[held.cell.column].middle).concat(gap === firstGap ? trunkX : railX, gap === firstGap && railX !== null ? railX : []);
      holdsLines.buses.push({ gap, left: Math.min(...ends), right: Math.max(...ends) });
    });
    partsHeld.forEach((held) => {
      const { middle } = columns[held.cell.column];
      if (held.multiplicity) holdsLines.multiplicities.push({ gap: held.cell.row, left: middle - held.multiplicity.length * LETTER_WIDTH - 2 * SPACE_BESIDE_MULTIPLICITY, right: middle });
      holdsLinks.push({ from: cell, to: held.cell, isBeside: false, railX, multiplicity: held.multiplicity });
    });
  });
  return { holdsLines, holdsLinks };
}

/**
 * The ways of the arrows and the places of their names, with more lanes to choose from until every name has one.
 * Lanes that make the picture wider come only when no way is found without; a name that stands over another arrow
 * is then better than a picture that no longer fits, and the fewer of them the better.
 */
function routeLinks(arrangement, links, holders, cellOfBox) {
  const labelWidths = links.map((link) => labelSizeOf(link.label).width);
  const occupied = new Set(arrangement.cells.map((cell) => cell.row + ',' + cell.column)), withOwnWay = new Set();
  let covered = null, coveringCount = Infinity;
  for (let attempt = 0; attempt < MOST_ATTEMPTS; attempt++) {
    const across = placeColumns(arrangement, covered ? 0 : Math.floor(attempt / ATTEMPTS_PER_WIDTH)), { holdsLines, holdsLinks } = linesOfHolders(holders, across);
    const routes = routesOfLinks(links.map(({ kind, holder, target }, index) => ({ holderCell: cellOfBox.get(holder), targetCell: cellOfBox.get(target), sharedWay: withOwnWay.has(index) ? null : kind + ' to ' + target })),
      { stops: across.stops, gapCount: arrangement.rowCount + 1, laneCount: LANES_AT_FIRST + attempt * LANES_MORE, holdsLines, isEmpty: (row, column) => !occupied.has(row + ',' + column) });
    if (!routes) continue;
    const { places, covering } = placesOfLabels(routes, labelWidths, { stops: across.stops, width: across.width, holdsLines });
    const found = { ...across, holdsLinks, routes, labels: places };
    if (!covering.length) return found;
    if (covering.length < coveringCount && places.every(Boolean)) { covered = found; coveringCount = covering.length; }
    if (covered && covering.every((link) => withOwnWay.has(link))) return covered;
    // Each way of its own takes a place on the side of a box: first for the names that stand nowhere at all.
    const nameless = covering.filter((link) => !places[link]);
    (nameless.length ? nameless : covering).forEach((link) => withOwnWay.add(link));
  }
  if (covered) return covered;
  throw new Error('no way found for ' + links.map(({ holder, target, label }) => holder + ' -' + label + '-> ' + target).join(', '));
}

/** From top to bottom: the rows, the lanes in use between them, and the line over a row to its parts. */
function placeRows({ cells, rowCount, shelfRows }, boxHeights, { routes, labels, holdsLinks }) {
  const lanesInUse = Array.from({ length: rowCount + 1 }, () => new Set());
  routes.forEach(({ places }) => places.slice(1).forEach((place, index) => { if (place.stop !== places[index].stop) lanesInUse[place.gap].add(place.lane); }));
  labels.forEach(({ gap, lane }) => lanesInUse[gap].add(lane));
  // A tap on one name must not reach another: two that stand over each other are a tap apart.
  const isOverOther = (one, other) => Math.abs(one.middle - other.middle) < (Math.max(one.width, TAP_HEIGHT) + Math.max(other.width, TAP_HEIGHT)) / 2;
  const laneY = new Map(), rowTops = [], gapTops = [], gapLaneBottoms = [];
  let y = 0;
  for (let gap = 0; gap <= rowCount; gap++) {
    const lanes = [...lanesInUse[gap]].sort((one, other) => one - other), top = y, placed = [];
    lanes.forEach((lane, index) => {
      const labelsHere = labels.filter((label) => label.gap === gap && label.lane === lane);
      const middleY = Math.max(index ? placed[index - 1].y + LANE_HEIGHT : top + SPACE_OVER_FIRST_LANE, ...placed.map((above) => (above.labels.some((one) => labelsHere.some((other) => isOverOther(one, other))) ? above.y + TAP_HEIGHT : top)));
      placed.push({ y: middleY, labels: labelsHere }); laneY.set(gap + ',' + lane, middleY);
    });
    gapTops.push(top);
    const lanesBottom = placed.length ? placed.at(-1).y + SPACE_UNDER_LAST_LANE : top; gapLaneBottoms.push(lanesBottom);
    const isAtEdge = gap === 0 || gap === rowCount, hasLineAbove = holdsLinks.some((holdsLink) => !holdsLink.isBeside && holdsLink.to.row === gap);
    y = lanesBottom + (isAtEdge ? SPACE_AT_EDGE : hasLineAbove ? HOLDS_LINE_HEIGHT : SPACE_BETWEEN_BLOCKS);
    if (!isAtEdge) y = Math.max(y, top + SMALLEST_ROW_GAP);
    if (gap === rowCount) break;
    rowTops.push(y);
    y += Math.max(...cells.filter((cell) => cell.row === gap).map((cell) => boxHeights.get(cell.id)));
  }
  return { rowTops, laneY, gapTops, gapLaneBottoms, shelfRows, height: y };
}

/** The points of a line without those that lie between two others on the same stretch. */
function withoutPointsBetween(points) {
  return points.filter((point, index) => {
    const before = points[index - 1], after = points[index + 1]; if (!before || !after) return true;
    return !(before[0] === point[0] && point[0] === after[0]) && !(before[1] === point[1] && point[1] === after[1]);
  });
}

function placeFullState(arrangement, boxHeights, links) {
  const cellOfBox = new Map(arrangement.cells.map((cell) => [cell.id, cell])), holders = holdersOf(arrangement.variableTrees, cellOfBox);
  const across = routeLinks(arrangement, links, holders, cellOfBox), down = placeRows(arrangement, boxHeights, across);
  const { columns, stops } = across, { rowTops, laneY } = down;
  const sideOfBox = (cell, side) => rowTops[cell.row] + (side === Side.Above ? 0 : boxHeights.get(cell.id));
  const boxes = arrangement.cells.map((cell) => ({ id: cell.id, x: columns[cell.column].left, y: rowTops[cell.row], width: columns[cell.column].width, height: boxHeights.get(cell.id) }));
  const blocks = arrangement.blocks.map((block) => {
    const first = columns[block.column], last = columns[block.columnAfter - 1], top = rowTops[block.row] - BLOCK_EDGE;
    const boxBottoms = arrangement.cells.filter((cell) => cell.row >= block.row && cell.row < block.rowAfter && cell.column >= block.column && cell.column < block.columnAfter).map((cell) => sideOfBox(cell, Side.Below));
    return { id: block.id, x: first.left - BLOCK_EDGE, y: top, width: last.left + last.width - first.left + 2 * BLOCK_EDGE, height: Math.max(...boxBottoms) + SPACE_UNDER_BLOCK - top };
  });
  const holds = across.holdsLinks.map(({ from, to, isBeside, railX, multiplicity }) => {
    if (isBeside) {
      const y = rowTops[from.row] + ROOT_LINK_Y, left = columns[from.column].left + columns[from.column].width, right = columns[to.column].left;
      return { from: from.id, to: to.id, points: [[left, y], [right, y]], multiplicity: multiplicity && { text: multiplicity, x: (left + right) / 2, y: y - LANE_HEIGHT / 2, isCentred: true } };
    }
    const busY = (gap) => rowTops[gap] - BUS_ABOVE_ROW, startX = columns[from.column].middle, endX = columns[to.column].middle, firstGap = from.row + 1;
    const start = [[startX, sideOfBox(from, Side.Below)], [startX, busY(firstGap)]], overOtherRows = to.row > firstGap ? [[railX, busY(firstGap)], [railX, busY(to.row)]] : [];
    return { from: from.id, to: to.id, points: withoutPointsBetween([...start, ...overOtherRows, [endX, busY(to.row)], [endX, rowTops[to.row]]]),
      multiplicity: multiplicity && { text: multiplicity, x: endX - SPACE_BESIDE_MULTIPLICITY, y: rowTops[to.row] - BUS_ABOVE_ROW / 2, isCentred: false } };
  });
  const arrows = links.map((link, index) => {
    const { start, end, places } = across.routes[index], label = across.labels[index];
    // A place in a lane that nothing runs along has no height of its own: the way goes straight through it.
    const wayPoints = places.filter((place) => laneY.has(place.gap + ',' + place.lane)).map((place) => [stops[place.stop].x, laneY.get(place.gap + ',' + place.lane)]);
    const points = withoutPointsBetween([[stops[start.stop].x, sideOfBox(cellOfBox.get(link.holder), start.side)], ...wayPoints, [stops[end.stop].x, sideOfBox(cellOfBox.get(link.target), end.side)]]);
    return { points, label: { x: label.middle - label.width / 2, y: laneY.get(label.gap + ',' + label.lane) - LANE_HEIGHT / 2, width: label.width, height: LANE_HEIGHT } };
  });
  return { width: across.width, height: down.height, boxes, blocks, holds, arrows };
}
export { arrangeFullState, placeFullState, labelSizeOf };
