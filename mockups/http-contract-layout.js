// Where everything stands in the drawing of the HTTP contract, for the width there is: the actors on the left, the
// routes in the middle, the elements they come from on the right, on one row with their route. The lines of an
// actor leave it together and go up and down in a lane of its own before the routes; those to an action without a
// route go on to the action. What the rows are: http-contract-rows.js.
// The page has this code put in by build-review-app.py; node --test imports it.
//
//   contractColumns(width, actorCount) -> { actors, routes, elements: { x, width }, isNarrow }   before the boxes are measured
//   placeHttpContract(contract, columns, heights) -> { height, actorBoxes, routeBoxes, elementBoxes, resourceBlocks, actorLines, routeLines }
//     heights         { actors, routes, elements }: Map(id of the actor or of the row -> height of its box)
//     the boxes       Map(the same id -> { x, y, width, height })
//     resourceBlocks  [{ x, y, width, height }], one behind the routes of each resource
//     actorLines      [{ actorId, stretches: [[from, to]] }], a point is [x, y]; no two stretches of a line lie on each other
//     routeLines      [{ rowId, stretches }]
const LANE_WIDTH = 9, SPACE_BESIDE_LANES = 11, NARROW_WIDTH = 620;
const SPACE_BEFORE_ELEMENTS = { narrow: 14, wide: 56 };
// On a phone each column just holds a long word, such as `configuration`, on one line.
const COLUMN_SHARES = { actors: 0.235, routes: 0.395, elements: 0.37 },LARGEST_WIDTHS = { actors: 150, routes: 320, elements: 280 };
const ROW_GAP = 10, RESOURCE_GAP = 24, BLOCK_MARGIN = 6, ACTOR_GAP = 14;
const LINE_DISTANCE = 8, SMALLEST_LINE_DISTANCE = 4, SPACE_AT_BOX_CORNER = 8;

const middleOf = (box) => box.y + box.height / 2;

function contractColumns(width, actorCount) {
  const isNarrow = width < NARROW_WIDTH, beforeElements = isNarrow ? SPACE_BEFORE_ELEMENTS.narrow : SPACE_BEFORE_ELEMENTS.wide;
  const beforeRoutes = actorCount ? 2 * SPACE_BESIDE_LANES + (actorCount - 1) * LANE_WIDTH : 0;
  // The block behind the routes stands out of their column by its margin.
  const room = width - beforeRoutes - beforeElements - 2 * BLOCK_MARGIN, shares = actorCount ? 1 : 1 - COLUMN_SHARES.actors;
  const widthOf = (column) => Math.floor(Math.min(room * COLUMN_SHARES[column] / shares, LARGEST_WIDTHS[column]));
  const actors = { x: 0, width: actorCount ? widthOf('actors') : 0 };
  const routes = { x: actors.width + beforeRoutes + BLOCK_MARGIN, width: widthOf('routes') };
  return { actors, routes, elements: { x: routes.x + routes.width + BLOCK_MARGIN + beforeElements, width: widthOf('elements') }, isNarrow };
}

/** Each route level with its element, from the top down, and a block behind the routes of each resource. */
function placeRows(rows, columns, heights) {
  const routeBoxes = new Map(), elementBoxes = new Map(), resourceBlocks = [];
  let y = 0, rowAbove = null, block = null;
  rows.forEach((row) => {
    const elementHeight = heights.elements.get(row.id), routeHeight = row.route ? heights.routes.get(row.id) : 0, height = Math.max(elementHeight, routeHeight);
    const isFirstOfGroup = !rowAbove || rowAbove.resource !== row.resource;
    if (!rowAbove) y = BLOCK_MARGIN; else y += isFirstOfGroup ? RESOURCE_GAP : ROW_GAP;
    elementBoxes.set(row.id, { x: columns.elements.x, y: y + (height - elementHeight) / 2, width: columns.elements.width, height: elementHeight });
    if (row.route) {
      routeBoxes.set(row.id, { x: columns.routes.x, y: y + (height - routeHeight) / 2, width: columns.routes.width, height: routeHeight });
      if (isFirstOfGroup) { block = { x: columns.routes.x - BLOCK_MARGIN, y: y - BLOCK_MARGIN, width: columns.routes.width + 2 * BLOCK_MARGIN, height: 0 }; resourceBlocks.push(block); }
      block.height = y + height + BLOCK_MARGIN - block.y;
    }
    y += height; rowAbove = row;
  });
  return { routeBoxes, elementBoxes, resourceBlocks, height: y + BLOCK_MARGIN };
}

/** Each actor beside the middle of what it does, one under the other; one that does nothing drawn comes last. */
function placeActors(actors, rows, elementBoxes, columns, heights) {
  const wantedMiddles = new Map(actors.map((actor) => {
    const middles = rows.filter((row) => row.actorIds.includes(actor.id)).map((row) => middleOf(elementBoxes.get(row.id)));
    return [actor.id, middles.length ? middles.reduce((sum, middle) => sum + middle, 0) / middles.length : Infinity];
  }));
  const actorBoxes = new Map();
  let nextY = BLOCK_MARGIN;
  // Two that both do nothing keep the order they are declared in.
  [...actors].sort((one, other) => (wantedMiddles.get(one.id) === wantedMiddles.get(other.id) ? 0 : wantedMiddles.get(one.id) - wantedMiddles.get(other.id))).forEach(({ id }) => {
    const height = heights.actors.get(id), wantedMiddle = wantedMiddles.get(id);
    const y = wantedMiddle === Infinity ? nextY : Math.max(nextY, wantedMiddle - height / 2);
    actorBoxes.set(id, { x: columns.actors.x, y, width: columns.actors.width, height });
    nextY = y + height + ACTOR_GAP;
  });
  return actorBoxes;
}

/** The height at which the lines of an actor leave its box: that of one of its rows where it can, never on the line of another actor. */
function leavingHeight(actorBox, ownHeights, takenHeights) {
  const first = actorBox.y + SPACE_AT_BOX_CORNER, last = actorBox.y + actorBox.height - SPACE_AT_BOX_CORNER, middle = middleOf(actorBox);
  const besideMiddle = [middle];
  for (let distance = 1; middle + distance <= last; distance++) besideMiddle.push(middle - distance, middle + distance);
  const straight = ownHeights.filter((height) => height >= first && height <= last).sort((one, other) => Math.abs(one - middle) - Math.abs(other - middle));
  const isFree = (height) => takenHeights.every((taken) => Math.abs(taken - height) >= SMALLEST_LINE_DISTANCE);
  return [...straight, ...besideMiddle].find(isFree) ?? middle;
}

function lineActors(rows, actorBoxes, placedRows, columns) {
  const actorIds = [...actorBoxes.keys()], firstLaneX = columns.actors.x + columns.actors.width + SPACE_BESIDE_LANES;
  const arrivalsOfActors = new Map(actorIds.map((actorId) => [actorId, []]));
  rows.forEach((row) => {
    const box = placedRows.routeBoxes.get(row.id) || placedRows.elementBoxes.get(row.id), arriving = actorIds.filter((actorId) => row.actorIds.includes(actorId));
    arriving.forEach((actorId, index) => arrivalsOfActors.get(actorId).push([box.x, middleOf(box) + (index - (arriving.length - 1) / 2) * LINE_DISTANCE]));
  });
  return actorIds.flatMap((actorId, lane) => {
    const arrivals = arrivalsOfActors.get(actorId); if (!arrivals.length) return [];
    const box = actorBoxes.get(actorId), laneX = firstLaneX + lane * LANE_WIDTH, arrivalHeights = arrivals.map(([, y]) => y);
    // Only the lines that start in a lane further left run beside where this one leaves its actor.
    const takenHeights = actorIds.slice(0, lane).flatMap((other) => arrivalsOfActors.get(other).map(([, y]) => y));
    const leavingY = leavingHeight(box, arrivalHeights, takenHeights);
    const top = Math.min(leavingY, ...arrivalHeights), bottom = Math.max(leavingY, ...arrivalHeights);
    const inLane = top < bottom ? [[[laneX, top], [laneX, bottom]]] : [];
    return [{ actorId, stretches: [[[box.x + box.width, leavingY], [laneX, leavingY]], ...inLane, ...arrivals.map((arrival) => [[laneX, arrival[1]], arrival])] }];
  });
}

function placeHttpContract(contract, columns, heights) {
  const placedRows = placeRows(contract.rows, columns, heights), { routeBoxes, elementBoxes, resourceBlocks } = placedRows;
  const actorBoxes = placeActors(contract.actors, contract.rows, elementBoxes, columns, heights);
  const routeLines = contract.rows.filter((row) => row.route).map((row) => {
    const routeBox = routeBoxes.get(row.id), y = middleOf(routeBox);
    return { rowId: row.id, stretches: [[[routeBox.x + routeBox.width, y], [elementBoxes.get(row.id).x, y]]] };
  });
  const height = Math.max(placedRows.height, ...[...actorBoxes.values()].map((box) => box.y + box.height));
  return { height, actorBoxes, routeBoxes, elementBoxes, resourceBlocks, actorLines: lineActors(contract.rows, actorBoxes, placedRows, columns), routeLines };
}
export { contractColumns, placeHttpContract };
