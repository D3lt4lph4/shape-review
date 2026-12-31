// Where everything stands in the drawing of the rules of a model: the rules on the left, and what covers each rule on
// the right, one under the other beside it. What the rows are: model-rules-rows.js.
// The page has this code put in by build-review-app.py; node --test imports it.
//
//   ruleColumns(frameWidth) -> { rules, covers: { x, width }, drawingWidth, isNarrow }   before the boxes are measured
//     drawingWidth    more than the frame only where both columns at their smallest do not fit in it: the frame then
//                     moves sideways over the drawing
//   placeModelRules(modelRules, columns, heights) -> { height, ruleBoxes, coverBoxes, ruleLines }
//     heights         { rules, covers }: Map(id -> height of its box)
//     the boxes       Map(the same id -> { x, y, width, height })
//     ruleLines       [{ ruleId, stretches: [[from, to]] }], a point is [x, y]; for each rule with something beside it
const NARROW_WIDTH = 620, SPACE_BEFORE_COVERS = { narrow: 18, wide: 44 };
// The smallest hold a long word, such as `Configuration`, on one line.
const SMALLEST_WIDTHS = { rules: 112, covers: 124 }, LARGEST_WIDTHS = { rules: 300, covers: 420 };
const SHARES_OF_ROOM_LEFT = { rules: 0.45, covers: 0.55 };
const FIRST_Y = 2, COVER_GAP = 6, ROW_GAP = 16, RULE_KIND_GAP = 34;

const middleOf = (box) => box.y + box.height / 2;

function ruleColumns(frameWidth) {
  const isNarrow = frameWidth < NARROW_WIDTH, beforeCovers = isNarrow ? SPACE_BEFORE_COVERS.narrow : SPACE_BEFORE_COVERS.wide;
  const roomLeft = Math.max(0, frameWidth - beforeCovers - SMALLEST_WIDTHS.rules - SMALLEST_WIDTHS.covers);
  const widthOf = (column) => Math.floor(Math.min(SMALLEST_WIDTHS[column] + roomLeft * SHARES_OF_ROOM_LEFT[column], LARGEST_WIDTHS[column]));
  const rules = { x: 0, width: widthOf('rules') };
  const covers = { x: rules.width + beforeCovers, width: widthOf('covers') };
  return { rules, covers, drawingWidth: covers.x + covers.width, isNarrow };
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

function placeModelRules({ rows }, columns, heights) {
  const { ruleBoxes, coverBoxes, height } = placeRows(rows, columns, heights);
  const ruleLines = rows.filter((row) => row.ruleCovers.length).map((row) => lineToCovers(row, ruleBoxes.get(row.id), coverBoxes));
  return { height, ruleBoxes, coverBoxes, ruleLines };
}
export { ruleColumns, placeModelRules };
