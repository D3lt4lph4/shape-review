// The layout of the functional models of one graph file (docs/graph-format.md, "The model"), worked
// out with elkjs, one drawing per model:
//   import { placeModels } from './model-layout.mjs'; const layout = await placeModels(graph);
//
// Four columns: the actions, the variables they change, the state functions that read them, the
// invariants built from those. An element that several models share stands in the first of them.
// Only the links from one column to the next are drawn. What keeps an invariant would cross the whole
// drawing: the page draws those links for the invariant or the action selected.
import ELK from 'elkjs';

export const ModelLinkKind = Object.freeze({ Changes: 'changes', Reads: 'reads', BuiltFrom: 'builtFrom', KeptBy: 'keptBy' });
export const ElementKind = Object.freeze({ Action: 'action', Variable: 'variable', StateFunction: 'stateFunction', Invariant: 'invariant' });

const COLUMN_KINDS = [ElementKind.Action, ElementKind.Variable, ElementKind.StateFunction, ElementKind.Invariant];
const ELEMENT_WIDTH = 176, LINE_HEIGHT = 18, HEIGHT_AROUND_NAME = 22;
const LETTERS_PER_LINE = 20;     // of the widest letters a name is likely to have
const COLUMN_TITLE_HEIGHT = 30, MARGIN = 6;
const GAP_BETWEEN_ELEMENTS = 14, SMALLEST_GAP_BETWEEN_COLUMNS = 44, GAP_BESIDE_LANES = 20, GAP_BETWEEN_LANES = 8;

/** How many lines a name takes in its box, broken between words and inside a word too long. */
function lineCount(name) {
  let lines = 1, lettersOnLine = 0;
  name.split(' ').forEach((word) => {
    const lettersWithSpace = lettersOnLine ? lettersOnLine + 1 + word.length : word.length;
    if (lettersWithSpace <= LETTERS_PER_LINE) { lettersOnLine = lettersWithSpace; return; }
    if (lettersOnLine) lines += 1;
    lines += Math.ceil(word.length / LETTERS_PER_LINE) - 1;
    lettersOnLine = word.length % LETTERS_PER_LINE || LETTERS_PER_LINE;
  });
  return lines;
}

/** Whether a link goes from one column to the next, by the kinds of the element it leaves and of the one it reaches. */
function isDrawn(link, fromKind, toKind) {
  if (link.kind === ModelLinkKind.Reads) return fromKind === ElementKind.StateFunction;
  if (link.kind === ModelLinkKind.BuiltFrom) return fromKind === ElementKind.Invariant && toKind === ElementKind.StateFunction;
  return link.kind === ModelLinkKind.Changes;
}

/** The two ends of a link as it is drawn, from left to right: from what is read to what reads it. */
function drawnEnds(link) {
  return link.kind === ModelLinkKind.Changes ? { left: link.from, right: link.to } : { left: link.to, right: link.from };
}

/** The top of each element: elkjs orders the columns and sets each invariant beside what it is built from. */
async function placeInColumns(elk, elements, drawnLinks) {
  const drawing = await elk.layout({
    id: 'model',
    children: elements.map((element) => ({
      id: element.id, width: ELEMENT_WIDTH, height: HEIGHT_AROUND_NAME + lineCount(element.name) * LINE_HEIGHT,
      layoutOptions: { 'elk.partitioning.partition': String(COLUMN_KINDS.indexOf(element.kind)) },
    })),
    edges: drawnLinks.map((link, index) => ({ id: 'link' + index, sources: [drawnEnds(link).left], targets: [drawnEnds(link).right] })),
    layoutOptions: {
      'elk.algorithm': 'layered', 'elk.direction': 'RIGHT', 'elk.edgeRouting': 'ORTHOGONAL', 'elk.partitioning.activate': 'true',
      'elk.separateConnectedComponents': 'false', 'elk.layered.nodePlacement.strategy': 'NETWORK_SIMPLEX', 'elk.spacing.nodeNode': String(GAP_BETWEEN_ELEMENTS),
      'elk.padding': `[top=${COLUMN_TITLE_HEIGHT},left=${MARGIN},bottom=${MARGIN},right=${MARGIN}]`,
    },
  });
  const boxes = drawing.children.map((box) => ({ id: box.id, y: Math.round(box.y), h: box.height }));
  const kindOf = Object.fromEntries(elements.map((element) => [element.id, element.kind]));
  const columns = COLUMN_KINDS.map((kind) => ({ kind, boxes: boxes.filter((box) => kindOf[box.id] === kind).sort((above, below) => above.y - below.y) }))
    .filter((column) => column.boxes.length);
  // elkjs centres the few variables on the many state functions that read them: the actions and the
  // variables, which are read first, go back to the top.
  columns.filter((column) => column.kind === ElementKind.Action || column.kind === ElementKind.Variable).forEach((column) => {
    let top = COLUMN_TITLE_HEIGHT;
    column.boxes.forEach((box) => { box.y = top; top += box.h + GAP_BETWEEN_ELEMENTS; });
  });
  return columns;
}

/**
 * The links between two columns side by side. Those of one element leave it as one line, which goes
 * up and down in a lane of its own; two lines share a lane when they do not meet.
 */
function routesBetween(leftBoxes, rightBoxes, links) {
  const middleOf = Object.fromEntries([...leftBoxes, ...rightBoxes].map((box) => [box.id, box.y + box.h / 2]));
  const lanes = [], routes = [];
  leftBoxes.forEach((leftBox) => {
    const itsLinks = links.filter((link) => drawnEnds(link).left === leftBox.id);
    if (!itsLinks.length) return;
    const heights = [middleOf[leftBox.id], ...itsLinks.map((link) => middleOf[drawnEnds(link).right])];
    const span = { top: Math.min(...heights), bottom: Math.max(...heights) };
    let laneIndex = lanes.findIndex((spans) => spans.every((other) => span.bottom < other.top - GAP_BETWEEN_LANES || span.top > other.bottom + GAP_BETWEEN_LANES));
    if (laneIndex < 0) laneIndex = lanes.push([]) - 1;
    lanes[laneIndex].push(span);
    itsLinks.forEach((link) => routes.push({ link, laneIndex, startY: middleOf[leftBox.id], endY: middleOf[drawnEnds(link).right] }));
  });
  return { routes, width: Math.max(SMALLEST_GAP_BETWEEN_COLUMNS, 2 * GAP_BESIDE_LANES + (lanes.length - 1) * GAP_BETWEEN_LANES) };
}

async function placeModel(elk, model, graph) {
  const elements = graph.nodes.filter((node) => node.models && node.models[0] === model.id && COLUMN_KINDS.includes(node.kind));
  const kindOf = Object.fromEntries(elements.map((element) => [element.id, element.kind]));
  const drawnLinks = graph.links.filter((link) => kindOf[link.from] && kindOf[link.to] && isDrawn(link, kindOf[link.from], kindOf[link.to]));
  const placedModel = { id: model.id, w: 0, h: 0, columns: [], elements: {}, links: [] };
  if (!elements.length) return placedModel;

  const columns = await placeInColumns(elk, elements, drawnLinks);
  let columnX = MARGIN;
  columns.forEach((column, index) => {
    placedModel.columns.push({ kind: column.kind, x: columnX });
    column.boxes.forEach((box) => {
      placedModel.elements[box.id] = { x: columnX, y: box.y, w: ELEMENT_WIDTH, h: box.h };
      placedModel.h = Math.max(placedModel.h, box.y + box.h + MARGIN);
    });
    const columnEnd = columnX + ELEMENT_WIDTH;
    placedModel.w = columnEnd + MARGIN;
    if (index === columns.length - 1) return;
    const { routes, width } = routesBetween(column.boxes, columns[index + 1].boxes, drawnLinks);
    columnX = columnEnd + width;
    routes.forEach(({ link, laneIndex, startY, endY }) => {
      const laneX = columnEnd + GAP_BESIDE_LANES + laneIndex * GAP_BETWEEN_LANES;
      const points = startY === endY ? [[columnEnd, startY], [columnX, endY]] : [[columnEnd, startY], [laneX, startY], [laneX, endY], [columnX, endY]];
      placedModel.links.push({ from: link.from, to: link.to, kind: link.kind, points });
    });
  });
  return placedModel;
}

/** Every model of the graph with the place of its elements and links, in the order of the graph. */
export async function placeModels(graph) {
  const elk = new ELK(), placedModels = [];
  for (const model of graph.nodes.filter((node) => node.kind === 'model')) placedModels.push(await placeModel(elk, model, graph));
  return { models: placedModels };
}
