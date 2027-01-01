// Where everything stands in the drawing of one process. The statuses stand in one row, from left to right, the start
// dot before them. An arrow to the next one runs along the row; one that passes over a status runs above the row, one
// that goes back runs under it, and one from a status to itself runs just under that status. Arrows that would run
// along each other have lanes of their own, the longer further from the row. The names on an arrow stand in the space
// between two statuses, where no arrow goes up or down, so that none is crossed out; those of an arrow from a status to
// itself stand under the status, between the two ends. What the statuses and arrows are: process-steps.js.
// The page has this code put in by build-review-app.py; node --test imports it.
//
//   placeProcess(diagram, sizes) -> { width, height, startDot, statusBoxes, labelBoxes, arrowLines }
//     sizes        { statuses: Map(status name -> { width, height }), labels: Map(arrow id -> { width, height }) }
//     startDot     { x, y, radius }, or null where no step creates
//     statusBoxes  Map(status name -> { x, y, width, height })
//     labelBoxes   Map(arrow id -> { x, y, width, height })
//     arrowLines   [{ arrowId, course, stretches: [[from, to]], head: { x, y, direction } }], a point is [x, y]
const ArrowCourse = Object.freeze({ AlongRow: 'alongRow', Above: 'above', Under: 'under', ToItself: 'toItself' });
const HeadDirection = Object.freeze({ Right: 'right', Down: 'down', Up: 'up' });
const EndSide = Object.freeze({ Leftward: 'leftward', Rightward: 'rightward' });

const START_RADIUS = 7, SMALLEST_GAP = 34, LABEL_MARGIN = 10, END_SPACING = 9, LOOP_FLANK = 6;
const LANE_GAP = 8, LABEL_CLEARANCE = 4, FIRST_Y = 2, LAST_MARGIN = 2;

const largestOf = (numbers) => Math.max(0, ...numbers);

/** The columns are the start dot, where there is one, then the statuses. */
function coursesOf(diagram) {
  const hasStart = diagram.arrows.some((arrow) => arrow.fromStatus === null);
  const columnNames = (hasStart ? [null] : []).concat(diagram.statuses.map((status) => status.name));
  const courses = diagram.arrows.map((arrow) => {
    const fromColumn = columnNames.indexOf(arrow.fromStatus), toColumn = columnNames.indexOf(arrow.toStatus);
    const course = toColumn === fromColumn ? ArrowCourse.ToItself : toColumn < fromColumn ? ArrowCourse.Under : toColumn === fromColumn + 1 ? ArrowCourse.AlongRow : ArrowCourse.Above;
    return { arrow, course, fromColumn, toColumn, firstColumn: Math.min(fromColumn, toColumn), lastColumn: Math.max(fromColumn, toColumn), lane: 0, gap: null };
  });
  return { hasStart, columnNames, courses };
}

const spanOf = (arrowCourse) => arrowCourse.lastColumn - arrowCourse.firstColumn;
const byLength = (one, other) => spanOf(one) - spanOf(other) || one.firstColumn - other.firstColumn;

/** Gives each arrow the first lane that no arrow runs in over the same columns; gives the number of lanes. */
function assignLanes(arrowCourses, firstLane) {
  const lanes = [];
  [...arrowCourses].sort(byLength).forEach((arrowCourse) => {
    const isFree = (others) => others.every((other) => Math.max(other.firstColumn, arrowCourse.firstColumn) >= Math.min(other.lastColumn, arrowCourse.lastColumn));
    let lane = lanes.findIndex(isFree);
    if (lane < 0) lane = lanes.push([]) - 1;
    lanes[lane].push(arrowCourse);
    arrowCourse.lane = firstLane + lane;
  });
  return firstLane + lanes.length;
}

/** The widths of the spaces between columns, each wide enough for the names that stand in it. */
function gapWidths(columnCount, courses, labelSizes) {
  const widths = Array.from({ length: Math.max(0, columnCount - 1) }, () => SMALLEST_GAP);
  const alongRow = courses.filter((arrowCourse) => arrowCourse.course === ArrowCourse.AlongRow);
  const overColumns = courses.filter((arrowCourse) => arrowCourse.course === ArrowCourse.Above || arrowCourse.course === ArrowCourse.Under).sort(byLength);
  [...alongRow, ...overColumns].forEach((arrowCourse) => {
    // The widest space there is already, so that the drawing grows as little as it can; else the one in the middle.
    const middle = (arrowCourse.firstColumn + arrowCourse.lastColumn - 1) / 2;
    const gapsPassed = Array.from({ length: spanOf(arrowCourse) }, (_, index) => arrowCourse.firstColumn + index);
    arrowCourse.gap = gapsPassed.sort((one, other) => widths[other] - widths[one] || Math.abs(one - middle) - Math.abs(other - middle))[0];
    widths[arrowCourse.gap] = Math.max(widths[arrowCourse.gap], labelSizes.get(arrowCourse.arrow.id).width + 2 * LABEL_MARGIN);
  });
  return widths;
}

/**
 * The ends of the arrows that leave or reach a column from above or from under: first those of arrows going left, then
 * right, and the one that runs furthest from the row innermost, so that arrows of one side do not cross.
 */
function endsAt(columnIndex, courses, course) {
  const ends = courses.filter((arrowCourse) => arrowCourse.course === course && (arrowCourse.fromColumn === columnIndex || arrowCourse.toColumn === columnIndex)).map((arrowCourse) => {
    const otherColumn = arrowCourse.fromColumn === columnIndex ? arrowCourse.toColumn : arrowCourse.fromColumn;
    return { arrowCourse, side: otherColumn < columnIndex ? EndSide.Leftward : EndSide.Rightward };
  });
  const leftward = ends.filter((end) => end.side === EndSide.Leftward).sort((one, other) => one.arrowCourse.lane - other.arrowCourse.lane);
  const rightward = ends.filter((end) => end.side === EndSide.Rightward).sort((one, other) => other.arrowCourse.lane - one.arrowCourse.lane);
  return { leftward, rightward };
}

const roomForEnds = (endCount) => (endCount + 1) * END_SPACING;

/** What a status box must be at least, for the ends of its arrows and for the names of one that leads back to it. */
function widthOfStatus(columnIndex, courses, measuredWidth, labelSizes) {
  const endsOfSides = [ArrowCourse.Above, ArrowCourse.Under].map((course) => endsAt(columnIndex, courses, course));
  const toItself = courses.find((arrowCourse) => arrowCourse.course === ArrowCourse.ToItself && arrowCourse.fromColumn === columnIndex);
  if (!toItself) return Math.max(measuredWidth, ...endsOfSides.map(({ leftward, rightward }) => roomForEnds(leftward.length + rightward.length)));
  const mostOnOneSide = largestOf(endsOfSides.flatMap(({ leftward, rightward }) => [leftward.length, rightward.length]));
  return Math.max(measuredWidth, labelSizes.get(toItself.arrow.id).width + 2 * LOOP_FLANK + 2 * roomForEnds(mostOnOneSide));
}

/** Where the two ends of an arrow from a status to itself stand: on both sides of its names. */
function loopEnds(box, labelWidth) {
  const middle = box.x + box.width / 2;
  return { leftX: middle - labelWidth / 2 - LOOP_FLANK, rightX: middle + labelWidth / 2 + LOOP_FLANK };
}

/** The x of each end: Map(arrow course -> Map(column -> x)). */
function endPositions(columnBoxes, courses, labelSizes) {
  const positions = new Map(courses.map((arrowCourse) => [arrowCourse, new Map()]));
  const spread = (ends, fromX, toX, columnIndex) => ends.forEach(({ arrowCourse }, index) => positions.get(arrowCourse).set(columnIndex, fromX + (toX - fromX) * (index + 1) / (ends.length + 1)));
  columnBoxes.forEach((box, columnIndex) => {
    const toItself = courses.find((arrowCourse) => arrowCourse.course === ArrowCourse.ToItself && arrowCourse.fromColumn === columnIndex);
    [ArrowCourse.Above, ArrowCourse.Under].forEach((course) => {
      const { leftward, rightward } = endsAt(columnIndex, courses, course);
      if (!toItself) { spread([...leftward, ...rightward], box.x, box.x + box.width, columnIndex); return; }
      const { leftX, rightX } = loopEnds(box, labelSizes.get(toItself.arrow.id).width);
      spread(leftward, box.x, leftX, columnIndex); spread(rightward, rightX, box.x + box.width, columnIndex);
    });
  });
  return positions;
}

/** The height of the names of each lane, from the one nearest the row. */
function laneHeights(arrowCourses, laneCount, labelSizes) {
  return Array.from({ length: laneCount }, (_, lane) => largestOf(arrowCourses.filter((arrowCourse) => arrowCourse.lane === lane).map(({ arrow }) => labelSizes.get(arrow.id).height)));
}

function placeProcess(diagram, sizes) {
  const { hasStart, columnNames, courses } = coursesOf(diagram);
  const coursesOfKind = (course) => courses.filter((arrowCourse) => arrowCourse.course === course);
  const labelHeight = ({ arrow }) => sizes.labels.get(arrow.id).height;
  const above = coursesOfKind(ArrowCourse.Above), under = coursesOfKind(ArrowCourse.Under), toItself = coursesOfKind(ArrowCourse.ToItself);
  const aboveLaneCount = assignLanes(above, 0);
  const underLaneCount = assignLanes(under, toItself.length ? 1 : 0);
  const widths = gapWidths(columnNames.length, courses, sizes.labels);

  const boxHeight = Math.max(2 * START_RADIUS, largestOf(diagram.statuses.map((status) => sizes.statuses.get(status.name).height)));
  const heightOverRowLine = Math.max(boxHeight / 2, largestOf(coursesOfKind(ArrowCourse.AlongRow).map((arrowCourse) => labelHeight(arrowCourse) + LABEL_CLEARANCE)));
  const aboveHeights = laneHeights(above, aboveLaneCount, sizes.labels);
  const rowY = FIRST_Y + aboveHeights.reduce((sum, height) => sum + height + LABEL_CLEARANCE + LANE_GAP, 0) + heightOverRowLine;

  const columnBoxes = [];
  let x = 0;
  columnNames.forEach((statusName, columnIndex) => {
    const width = statusName === null ? 2 * START_RADIUS : widthOfStatus(columnIndex, courses, sizes.statuses.get(statusName).width, sizes.labels);
    // The dot is as high as a status, for the arrows that leave it upwards.
    const height = statusName === null ? 2 * START_RADIUS : boxHeight;
    columnBoxes.push({ x, y: rowY - height / 2, width, height });
    x += width + (widths[columnIndex] ?? 0);
  });

  const aboveLineYs = [];
  aboveHeights.reduce((bottom, height, lane) => { aboveLineYs[lane] = bottom - LANE_GAP; return aboveLineYs[lane] - height - LABEL_CLEARANCE; }, rowY - heightOverRowLine);
  const underHeights = laneHeights([...toItself, ...under], underLaneCount, sizes.labels), underLineYs = [];
  const bottomOfDrawing = underHeights.reduce((top, height, lane) => { underLineYs[lane] = top + LANE_GAP + height + LABEL_CLEARANCE; return underLineYs[lane]; }, rowY + boxHeight / 2);

  const positions = endPositions(columnBoxes, courses, sizes.labels);
  const labelBoxes = new Map();
  const arrowLines = courses.map((arrowCourse) => {
    const { arrow, course, fromColumn, toColumn } = arrowCourse, from = columnBoxes[fromColumn], to = columnBoxes[toColumn], label = sizes.labels.get(arrow.id);
    const placeLabel = (middleX, lineY) => labelBoxes.set(arrow.id, { x: middleX - label.width / 2, y: lineY - LABEL_CLEARANCE - label.height, width: label.width, height: label.height });
    const middleOfGap = () => columnBoxes[arrowCourse.gap].x + columnBoxes[arrowCourse.gap].width + widths[arrowCourse.gap] / 2;
    const line = (stretches, direction) => { const [headX, headY] = stretches[stretches.length - 1][1]; return { arrowId: arrow.id, course, stretches, head: { x: headX, y: headY, direction } }; };
    const detour = (fromX, fromY, lineY, toX, toY, direction) => line([[[fromX, fromY], [fromX, lineY]], [[fromX, lineY], [toX, lineY]], [[toX, lineY], [toX, toY]]], direction);
    if (course === ArrowCourse.AlongRow) { placeLabel(middleOfGap(), rowY); return line([[[from.x + from.width, rowY], [to.x, rowY]]], HeadDirection.Right); }
    if (course === ArrowCourse.ToItself) {
      const { leftX, rightX } = loopEnds(from, label.width), lineY = underLineYs[0];
      placeLabel(from.x + from.width / 2, lineY);
      return detour(rightX, from.y + from.height, lineY, leftX, from.y + from.height, HeadDirection.Up);
    }
    const isAbove = course === ArrowCourse.Above, lineY = (isAbove ? aboveLineYs : underLineYs)[arrowCourse.lane];
    const edgeOf = (box) => (isAbove ? box.y : box.y + box.height);
    placeLabel(middleOfGap(), lineY);
    // The dot has no side to leave from: its lines start at its middle.
    const xAt = (columnIndex) => (columnNames[columnIndex] === null ? columnBoxes[columnIndex].x + START_RADIUS : positions.get(arrowCourse).get(columnIndex));
    return detour(xAt(fromColumn), edgeOf(from), lineY, xAt(toColumn), edgeOf(to), isAbove ? HeadDirection.Down : HeadDirection.Up);
  });

  const statusBoxes = new Map(columnNames.map((statusName, columnIndex) => [statusName, columnBoxes[columnIndex]]).filter(([statusName]) => statusName !== null));
  const last = columnBoxes[columnBoxes.length - 1];
  return {
    width: last ? last.x + last.width + LAST_MARGIN : 0, height: bottomOfDrawing + FIRST_Y,
    startDot: hasStart ? { x: START_RADIUS, y: rowY, radius: START_RADIUS } : null, statusBoxes, labelBoxes, arrowLines,
  };
}
export { ArrowCourse, HeadDirection, placeProcess };
