// The boxes on the left of a drawing and their lines to the boxes of the next column: the actors of the HTTP contract
// (http-contract-layout.js) and the variables that the rules read (model-rules-layout.js). The lines of one box leave
// it together, and go up and down in a lane of its own between the two columns.
// The page has this code put in by build-review-app.py; node --test imports it.
//
//   lineEnds     [{ box, startIds }], from the top down: a box that lines lead to, and the ids of those they come from
//   startBoxes   Map(id -> { x, y, width, height }), the boxes on the left from the top down
const LANE_WIDTH = 9, SPACE_BESIDE_LANES = 11, START_BOX_GAP = 14;
const LINE_DISTANCE = 8, SMALLEST_LINE_DISTANCE = 4, SPACE_AT_BOX_CORNER = 8;

const middleOf = (box) => box.y + box.height / 2;

/** The room that the lanes take between the two columns. */
function widthOfLanes(laneCount) { return laneCount ? 2 * SPACE_BESIDE_LANES + (laneCount - 1) * LANE_WIDTH : 0; }

/** Each box beside the middle of what its lines lead to, one under the other; one without a line comes last. */
function placeStartBoxes(startIds, lineEnds, column, heights, firstY) {
  const wantedMiddles = new Map(startIds.map((startId) => {
    const middles = lineEnds.filter((lineEnd) => lineEnd.startIds.includes(startId)).map((lineEnd) => middleOf(lineEnd.box));
    return [startId, middles.length ? middles.reduce((sum, middle) => sum + middle, 0) / middles.length : Infinity];
  }));
  const startBoxes = new Map();
  let nextY = firstY;
  // Two that both have no line keep the order they are given in.
  [...startIds].sort((one, other) => (wantedMiddles.get(one) === wantedMiddles.get(other) ? 0 : wantedMiddles.get(one) - wantedMiddles.get(other))).forEach((startId) => {
    const height = heights.get(startId), wantedMiddle = wantedMiddles.get(startId);
    const y = wantedMiddle === Infinity ? nextY : Math.max(nextY, wantedMiddle - height / 2);
    startBoxes.set(startId, { x: column.x, y, width: column.width, height });
    nextY = y + height + START_BOX_GAP;
  });
  return startBoxes;
}

/** The height at which the lines of a box leave it: that of one of their ends where it can, never on the line of another box. */
function leavingHeight(startBox, ownHeights, takenHeights) {
  const first = startBox.y + SPACE_AT_BOX_CORNER, last = startBox.y + startBox.height - SPACE_AT_BOX_CORNER, middle = middleOf(startBox);
  const besideMiddle = [middle];
  for (let distance = 1; middle + distance <= last; distance++) besideMiddle.push(middle - distance, middle + distance);
  const straight = ownHeights.filter((height) => height >= first && height <= last).sort((one, other) => Math.abs(one - middle) - Math.abs(other - middle));
  const isFree = (height) => takenHeights.every((taken) => Math.abs(taken - height) >= SMALLEST_LINE_DISTANCE);
  return [...straight, ...besideMiddle].find(isFree) ?? middle;
}

/** Where the lines that lead to one box reach it: side by side around its middle, closer where the box is too low for them. */
function arrivalHeights(box, lineCount) {
  const distance = lineCount > 1 ? Math.min(LINE_DISTANCE, (box.height - 2 * SPACE_AT_BOX_CORNER) / (lineCount - 1)) : 0;
  return Array.from({ length: lineCount }, (_, index) => middleOf(box) + (index - (lineCount - 1) / 2) * distance);
}

/** The lines of each box that has some: [{ startId, stretches: [[from, to]] }], a point is [x, y]. */
function linesThroughLanes(startBoxes, lineEnds, column) {
  const startIds = [...startBoxes.keys()], firstLaneX = column.x + column.width + SPACE_BESIDE_LANES;
  const arrivalsOfStarts = new Map(startIds.map((startId) => [startId, []]));
  lineEnds.forEach(({ box, startIds: idsOfEnd }) => {
    const arriving = startIds.filter((startId) => idsOfEnd.includes(startId)), heights = arrivalHeights(box, arriving.length);
    arriving.forEach((startId, index) => arrivalsOfStarts.get(startId).push([box.x, heights[index]]));
  });
  return startIds.flatMap((startId, lane) => {
    const arrivals = arrivalsOfStarts.get(startId); if (!arrivals.length) return [];
    const box = startBoxes.get(startId), laneX = firstLaneX + lane * LANE_WIDTH, ownHeights = arrivals.map(([, y]) => y);
    // Only the lines that start in a lane further left run beside where this one leaves its box.
    const takenHeights = startIds.slice(0, lane).flatMap((other) => arrivalsOfStarts.get(other).map(([, y]) => y));
    const leavingY = leavingHeight(box, ownHeights, takenHeights);
    const top = Math.min(leavingY, ...ownHeights), bottom = Math.max(leavingY, ...ownHeights);
    const inLane = top < bottom ? [[[laneX, top], [laneX, bottom]]] : [];
    return [{ startId, stretches: [[[box.x + box.width, leavingY], [laneX, leavingY]], ...inLane, ...arrivals.map((arrival) => [[laneX, arrival[1]], arrival])] }];
  });
}
export { widthOfLanes, placeStartBoxes, linesThroughLanes };
