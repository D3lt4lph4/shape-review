// Where everything stands in the drawing of the rules of a model: the variables they read on the left, the rules in
// the middle, and what covers each rule on the right, one under the other beside it. What the rows are:
// model-rules-rows.js. The lines from the variables: lines-through-lanes.js.
// The page has this code put in by build-review-app.py; node --test imports it.
//
//   ruleColumns(frameWidth, variableCount) -> { variables, rules, covers: { x, width }, drawingWidth, isNarrow }   before the boxes are measured
//     drawingWidth    more than the frame on a phone, where the frame then moves sideways over the drawing
//   placeModelRules(modelRules, columns, heights) -> { height, variableBoxes, ruleBoxes, coverBoxes, variableLines, ruleLines }
//     heights         { variables, rules, covers }: Map(id -> height of its box)
//     the boxes       Map(the same id -> { x, y, width, height })
//     variableLines   [{ variableId, stretches: [[from, to]] }], a point is [x, y]; no two stretches lie on each other
//     ruleLines       [{ ruleId, stretches }], for each rule with something beside it
import { widthOfLanes, placeStartBoxes, linesThroughLanes } from './lines-through-lanes.js';

const NARROW_WIDTH = 620, SPACE_BEFORE_COVERS = { narrow: 18, wide: 44 };
// The smallest hold a long word, such as `Configuration`, on one line.
const SMALLEST_WIDTHS = { variables: 104, rules: 112, covers: 124 }, LARGEST_WIDTHS = { variables: 190, rules: 300, covers: 420 };
const SHARES_OF_ROOM_LEFT = { variables: 0.2, rules: 0.35, covers: 0.45 };
const FIRST_Y = 2, COVER_GAP = 6, ROW_GAP = 16, RULE_KIND_GAP = 34;

const middleOf = (box) => box.y + box.height / 2;

function ruleColumns(frameWidth, variableCount) {
  const isNarrow = frameWidth < NARROW_WIDTH, beforeCovers = isNarrow ? SPACE_BEFORE_COVERS.narrow : SPACE_BEFORE_COVERS.wide, beforeRules = widthOfLanes(variableCount);
  const smallestVariables = variableCount ? SMALLEST_WIDTHS.variables : 0;
  const roomLeft = Math.max(0, frameWidth - beforeRules - beforeCovers - smallestVariables - SMALLEST_WIDTHS.rules - SMALLEST_WIDTHS.covers);
  const widthOf = (column) => Math.floor(Math.min(SMALLEST_WIDTHS[column] + roomLeft * SHARES_OF_ROOM_LEFT[column], LARGEST_WIDTHS[column]));
  const variables = { x: 0, width: variableCount ? widthOf('variables') : 0 };
  const rules = { x: variables.width + beforeRules, width: widthOf('rules') };
  const covers = { x: rules.x + rules.width + beforeCovers, width: widthOf('covers') };
  return { variables, rules, covers, drawingWidth: covers.x + covers.width, isNarrow };
}

/** Each rule level with the middle of what covers it, from the top down. */
function placeRows(rows, columns, heights) {
  const ruleBoxes = new Map(), coverBoxes = new Map();
  let y = FIRST_Y, rowAbove = null;
  rows.forEach((row) => {
    const ruleHeight = heights.rules.get(row.id), coverHeights = row.ruleCovers.map(({ id }) => heights.covers.get(id));
    const heightOfCovers = coverHeights.reduce((sum, height) => sum + height, 0) + Math.max(0, coverHeights.length - 1) * COVER_GAP, height = Math.max(ruleHeight, heightOfCovers);
    if (rowAbove) y += rowAbove.rule.kind === row.rule.kind ? ROW_GAP : RULE_KIND_GAP;
    ruleBoxes.set(row.id, { x: columns.rules.x, y: y + (height - ruleHeight) / 2, width: columns.rules.width, height: ruleHeight });
    let coverY = y + (height - heightOfCovers) / 2;
    row.ruleCovers.forEach(({ id }, index) => {
      coverBoxes.set(id, { x: columns.covers.x, y: coverY, width: columns.covers.width, height: coverHeights[index] });
      coverY += coverHeights[index] + COVER_GAP;
    });
    y += height; rowAbove = row;
  });
  return { ruleBoxes, coverBoxes, height: y + FIRST_Y };
}

/** One line from a rule that parts, halfway, to everything beside it. */
function lineToCovers(row, ruleBox, coverBoxes) {
  const boxesBeside = row.ruleCovers.map(({ id }) => coverBoxes.get(id)), ruleRight = ruleBox.x + ruleBox.width, partingX = (ruleRight + boxesBeside[0].x) / 2;
  const leavingY = middleOf(ruleBox), arrivals = boxesBeside.map((box) => [box.x, middleOf(box)]), lineHeights = [leavingY, ...arrivals.map(([, y]) => y)];
  const top = Math.min(...lineHeights), bottom = Math.max(...lineHeights), upright = top < bottom ? [[[partingX, top], [partingX, bottom]]] : [];
  return { ruleId: row.id, stretches: [[[ruleRight, leavingY], [partingX, leavingY]], ...upright, ...arrivals.map((arrival) => [[partingX, arrival[1]], arrival])] };
}

function placeModelRules({ variables, rows }, columns, heights) {
  const { ruleBoxes, coverBoxes, height: heightOfRows } = placeRows(rows, columns, heights);
  const lineEnds = rows.map((row) => ({ box: ruleBoxes.get(row.id), startIds: row.variableIds }));
  const variableBoxes = placeStartBoxes(variables.map(({ id }) => id), lineEnds, columns.variables, heights.variables, FIRST_Y);
  const variableLines = linesThroughLanes(variableBoxes, lineEnds, columns.variables).map(({ startId, stretches }) => ({ variableId: startId, stretches }));
  const ruleLines = rows.filter((row) => row.ruleCovers.length).map((row) => lineToCovers(row, ruleBoxes.get(row.id), coverBoxes));
  const height = Math.max(heightOfRows, ...[...variableBoxes.values()].map((box) => box.y + box.height + FIRST_Y));
  return { height, variableBoxes, ruleBoxes, coverBoxes, variableLines, ruleLines };
}
export { ruleColumns, placeModelRules };
