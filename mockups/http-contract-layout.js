// Where everything stands in the drawing of the HTTP contract, for the width there is: the actors on the left, the
// routes in the middle, the elements behind them on the right, one under the other beside their route. A route with
// several elements is as high as they are together, and a straight line leads from it to each. The lines of an
// actor leave it together and go up and down in a lane of its own before the routes; those to an action without a
// route go on to the action. What the routes and the rows are: http-contract-rows.js. The lines: lines-through-lanes.js.
// The page has this code put in by build-review-app.py; node --test imports it.
//
//   contractColumns(width, actorCount) -> { actors, routes, elements: { x, width }, isNarrow }   before the boxes are measured
//   placeHttpContract(contract, columns, heights) -> { height, actorBoxes, routeBoxes, elementBoxes, resourceBlocks, actorLines, routeLines }
//     heights         { actors, routes, elements }: Map(id of the actor, of the route or of the row -> height of its box)
//     the boxes       Map(the same id -> { x, y, width, height })
//     resourceBlocks  [{ x, y, width, height }], one behind the routes of each resource
//     actorLines      [{ actorId, stretches: [[from, to]] }], a point is [x, y]; no two stretches of a line lie on each other
//     routeLines      [{ rowId, stretches }], one from a route to each element behind it
import { widthOfLanes, placeStartBoxes, linesThroughLanes } from './lines-through-lanes.js';

const NARROW_WIDTH = 620, SPACE_BEFORE_ELEMENTS = { narrow: 14, wide: 56 };
// On a phone each column just holds a long word, such as `configuration`, on one line.
const COLUMN_SHARES = { actors: 0.235, routes: 0.395, elements: 0.37 },LARGEST_WIDTHS = { actors: 150, routes: 320, elements: 280 };
const ROW_GAP = 10, RESOURCE_GAP = 24, BLOCK_MARGIN = 6;

const middleOf = (box) => box.y + box.height / 2;

function contractColumns(width, actorCount) {
  const isNarrow = width < NARROW_WIDTH, beforeElements = isNarrow ? SPACE_BEFORE_ELEMENTS.narrow : SPACE_BEFORE_ELEMENTS.wide;
  const beforeRoutes = widthOfLanes(actorCount);
  // The block behind the routes stands out of their column by its margin.
  const room = width - beforeRoutes - beforeElements - 2 * BLOCK_MARGIN, shares = actorCount ? 1 : 1 - COLUMN_SHARES.actors;
  const widthOf = (column) => Math.floor(Math.min(room * COLUMN_SHARES[column] / shares, LARGEST_WIDTHS[column]));
  const actors = { x: 0, width: actorCount ? widthOf('actors') : 0 };
  const routes = { x: actors.width + beforeRoutes + BLOCK_MARGIN, width: widthOf('routes') };
  return { actors, routes, elements: { x: routes.x + routes.width + BLOCK_MARGIN + beforeElements, width: widthOf('elements') }, isNarrow };
}

/** The rows of each route together, and each row without a route by itself. */
function rowsBesideOneRoute(rows) {
  const groups = [];
  rows.forEach((row) => {
    const groupAbove = groups[groups.length - 1];
    if (groupAbove && row.route && groupAbove[0].route === row.route) groupAbove.push(row);
    else groups.push([row]);
  });
  return groups;
}

/**
 * Each route beside its elements, from the top down, and a block behind the routes of each resource. A route with one
 * element is level with it; one with several takes the height they take.
 */
function placeRows(rows, columns, heights) {
  const routeBoxes = new Map(), elementBoxes = new Map(), resourceBlocks = [];
  let y = 0, resourceAbove, block = null;
  rowsBesideOneRoute(rows).forEach((rowsOfRoute, index) => {
    const route = rowsOfRoute[0].route, resource = route ? route.resource : null;
    const elementHeights = rowsOfRoute.map((row) => heights.elements.get(row.id));
    const heightOfElements = elementHeights.reduce((sum, elementHeight) => sum + elementHeight, ROW_GAP * (rowsOfRoute.length - 1));
    const routeHeight = route ? heights.routes.get(route.id) : 0, height = Math.max(heightOfElements, routeHeight);
    const isFirstOfResource = index === 0 || resourceAbove !== resource;
    if (index === 0) y = BLOCK_MARGIN; else y += isFirstOfResource ? RESOURCE_GAP : ROW_GAP;
    let elementY = y + (height - heightOfElements) / 2;
    rowsOfRoute.forEach((row, place) => {
      elementBoxes.set(row.id, { x: columns.elements.x, y: elementY, width: columns.elements.width, height: elementHeights[place] });
      elementY += elementHeights[place] + ROW_GAP;
    });
    if (route) {
      const heightOfBox = rowsOfRoute.length > 1 ? height : routeHeight;
      routeBoxes.set(route.id, { x: columns.routes.x, y: y + (height - heightOfBox) / 2, width: columns.routes.width, height: heightOfBox });
      if (isFirstOfResource) { block = { x: columns.routes.x - BLOCK_MARGIN, y: y - BLOCK_MARGIN, width: columns.routes.width + 2 * BLOCK_MARGIN, height: 0 }; resourceBlocks.push(block); }
      block.height = y + height + BLOCK_MARGIN - block.y;
    }
    y += height; resourceAbove = resource;
  });
  return { routeBoxes, elementBoxes, resourceBlocks, height: y + BLOCK_MARGIN };
}

function placeHttpContract(contract, columns, heights) {
  const { routeBoxes, elementBoxes, resourceBlocks, height: heightOfRows } = placeRows(contract.rows, columns, heights);
  const lineEnds = rowsBesideOneRoute(contract.rows).map(([row]) => (row.route
    ? { box: routeBoxes.get(row.route.id), startIds: row.route.actorIds }
    : { box: elementBoxes.get(row.id), startIds: row.actorIds }));
  const actorBoxes = placeStartBoxes(contract.actors.map(({ id }) => id), lineEnds, columns.actors, heights.actors, BLOCK_MARGIN);
  const actorLines = linesThroughLanes(actorBoxes, lineEnds, columns.actors).map(({ startId, stretches }) => ({ actorId: startId, stretches }));
  const routeLines = contract.rows.filter((row) => row.route).map((row) => {
    const routeBox = routeBoxes.get(row.route.id), elementBox = elementBoxes.get(row.id), y = middleOf(elementBox);
    return { rowId: row.id, stretches: [[[routeBox.x + routeBox.width, y], [elementBox.x, y]]] };
  });
  const height = Math.max(heightOfRows, ...[...actorBoxes.values()].map((box) => box.y + box.height));
  return { height, actorBoxes, routeBoxes, elementBoxes, resourceBlocks, actorLines, routeLines };
}
export { contractColumns, placeHttpContract };
