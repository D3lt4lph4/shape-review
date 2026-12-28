// The ways of the arrows of the links between parts (links-between-parts.js) through the grid of the whole state, by the shortest way with the
// fewest bends and crossings. An arrow only ever runs in the gaps between the boxes, so it crosses no box; it
// crosses a line that says "holds", or another arrow, straight or not at all, and shares its way only with the
// arrows of its kind to the same box.
//
// Between two rows of boxes there are lanes, side by side; `lanes` counts them for each gap. A place
// on a way is { stop, gap, lane }: `stop` is an index in `stops`, the places from left to right where a way may
// go up or down, { x, column } over a box of that column or { x, columnGap } between two columns.

const Side = Object.freeze({ Above: 'above', Below: 'below' });
const Heading = Object.freeze({ Across: 'across', Along: 'along' });     // up or down; to the left or the right
const ROW_COST = 70, LANE_COST = 3, BEND_COST = 24, HOLDS_CROSSING_COST = 45, ARROW_CROSSING_COST = 30, NEIGHBOUR_PORT_COST = 40, SHARED_WAY_FACTOR = 0.35;

/** The lines that say "holds", asked for what a way meets: trunks, buses, rails and links to a root beside. */
function whatHoldsLinesMeet({ trunks, buses, rails, rootLinks, multiplicities }) {
  return {
    trunksBetween: (gap, x1, x2) => trunks.filter((trunk) => trunk.gap === gap && trunk.x > x1 && trunk.x < x2).length,
    busesAt: (gap, x) => buses.filter((bus) => bus.gap === gap && bus.left <= x && x <= bus.right).length,
    railBesideLanes: (gap, x) => rails.some((rail) => rail.x === x && rail.firstGap < gap && gap <= rail.lastGap),
    railBesideRow: (row, x) => rails.some((rail) => rail.x === x && rail.firstGap <= row && row < rail.lastGap),
    rootLinkAt: (row, columnGap) => rootLinks.some((link) => link.row === row && link.columnGap === columnGap),
    multiplicityAt: (gap, x) => multiplicities.some((text) => text.gap === gap && text.left <= x && x <= text.right),
  };
}

/** The places of a search that are still to be looked at, the cheapest first, the first found among equals. */
function openPlaces() {
  const heap = []; let found = 0;
  const isBefore = (one, other) => one.cost < other.cost || (one.cost === other.cost && one.order < other.order);
  const swap = (one, other) => { const held = heap[one]; heap[one] = heap[other]; heap[other] = held; };
  return {
    add(place) {
      heap.push({ ...place, order: found }); found += 1;
      for (let at = heap.length - 1; at > 0;) { const parent = (at - 1) >> 1; if (!isBefore(heap[at], heap[parent])) break; swap(at, parent); at = parent; }
    },
    takeCheapest() {
      if (!heap.length) return null;
      swap(0, heap.length - 1); const cheapest = heap.pop();
      for (let at = 0; ;) {
        const left = 2 * at + 1, right = left + 1; let first = at;
        if (left < heap.length && isBefore(heap[left], heap[first])) first = left;
        if (right < heap.length && isBefore(heap[right], heap[first])) first = right;
        if (first === at) break;
        swap(at, first); at = first;
      }
      return cheapest;
    },
  };
}

/**
 * The way of every link, or null when one finds none: [{ start, end, places }]. `links` are
 * [{ holderCell, targetCell, sharedWay }]; `start` and `end` are { stop, side }, the side of the box they are on;
 * those with the same `sharedWay` may run together, and one with null runs alone.
 * `isEmpty(row, column)` says that no box stands in a cell.
 */
function routesOfLinks(links, { stops, gapCount, laneCount, holdsLines, isEmpty }) {
  const holds = whatHoldsLinesMeet(holdsLines);
  const passing = new Map(), sharedWays = new Set(), startPorts = new Set(), endPorts = new Map();
  const placeCount = gapCount * laneCount, keyOf = (stop, line) => line * stops.length + stop;
  const portKey = (cell, stop, side) => [cell.row, cell.column, stop, side].join();
  const wayKey = (target, one, other) => target + '|' + Math.min(one, other) + '|' + Math.max(one, other);

  /** What it costs `target`'s arrow to go through a place, straight or with a bend; Infinity where it may not. */
  function costThrough(target, stop, line, arriving, leaving) {
    const gap = Math.floor(line / laneCount), besideRail = stops[stop].columnGap !== undefined && holds.railBesideLanes(gap, stops[stop].x);
    const bends = arriving !== leaving;
    if (besideRail && (bends || arriving === Heading.Across)) return Infinity;
    let cost = (bends ? BEND_COST : 0) + (besideRail ? HOLDS_CROSSING_COST : 0);
    for (const other of passing.get(keyOf(stop, line)) || []) {
      if (other.target === target) continue;
      if (bends || other.bends || other.arriving === arriving) return Infinity;
      cost += ARROW_CROSSING_COST;
    }
    return cost;
  }
  /** What it costs to go from a gap into the row under it, past the lines above that row. */
  function costIntoRow(gap, stop) {
    const { x } = stops[stop];
    return holds.multiplicityAt(gap, x) ? Infinity : holds.busesAt(gap, x) * HOLDS_CROSSING_COST;
  }
  function costPastRow(row, stop) {
    const { x, column, columnGap } = stops[stop];
    if (column !== undefined) return isEmpty(row, column) ? ROW_COST + costIntoRow(row, stop) : Infinity;
    if (holds.railBesideRow(row, x) || holds.rootLinkAt(row, columnGap)) return Infinity;
    return ROW_COST + costIntoRow(row, stop);
  }
  function neighbours(stop, line) {
    const found = [], gap = Math.floor(line / laneCount);
    if (stop > 0) found.push({ stop: stop - 1, line, heading: Heading.Along });
    if (stop < stops.length - 1) found.push({ stop: stop + 1, line, heading: Heading.Along });
    if (line > 0) found.push({ stop, line: line - 1, heading: Heading.Across });
    if (line < placeCount - 1) found.push({ stop, line: line + 1, heading: Heading.Across });
    return found.map((next) => {
      let cost = LANE_COST;
      if (next.heading === Heading.Along) {
        const left = stops[Math.min(stop, next.stop)].x, right = stops[Math.max(stop, next.stop)].x;
        cost = right - left + holds.trunksBetween(gap, left, right) * HOLDS_CROSSING_COST;
      } else if (Math.floor(next.line / laneCount) !== gap) cost = costPastRow(Math.min(gap, Math.floor(next.line / laneCount)), stop);
      return { ...next, cost };
    });
  }
  function portsOf(cell) {
    return stops.flatMap(({ column }, stop) => (column !== cell.column ? [] : [
      { stop, side: Side.Below, line: (cell.row + 1) * laneCount, cost: 0 },
      { stop, side: Side.Above, line: (cell.row + 1) * laneCount - 1, cost: costIntoRow(cell.row, stop) },
    ]));
  }

  function shortestRoute({ holderCell, targetCell, sharedWay }, index) {
    const target = sharedWay || 'alone ' + index;
    const ends = new Map();
    portsOf(targetCell).forEach((port) => {
      const key = portKey(targetCell, port.stop, port.side), taken = endPorts.get(key);
      if (startPorts.has(key) || (taken !== undefined && taken !== target)) return;
      const place = keyOf(port.stop, port.line); if (!ends.has(place) || ends.get(place).cost > port.cost) ends.set(place, port);
    });
    const open = openPlaces(), settled = new Set();
    portsOf(holderCell).forEach((port) => {
      const key = portKey(holderCell, port.stop, port.side);
      if (startPorts.has(key) || endPorts.has(key) || port.cost === Infinity) return;
      // Two arrows that leave a box side by side would leave no room for their names.
      const hasNeighbour = [port.stop - 1, port.stop + 1].some((stop) => startPorts.has(portKey(holderCell, stop, port.side)));
      open.add({ stop: port.stop, line: port.line, arriving: Heading.Across, cost: port.cost + (hasNeighbour ? NEIGHBOUR_PORT_COST : 0), start: port, before: null });
    });
    for (let at = open.takeCheapest(); at; at = open.takeCheapest()) {
      if (at.end) return { target, reached: at };
      const place = keyOf(at.stop, at.line), state = place + at.arriving;
      if (settled.has(state)) continue; settled.add(state);
      const end = ends.get(place);
      if (end && !(end.stop === at.start.stop && end.side === at.start.side && targetCell === holderCell)) {
        const cost = at.cost + end.cost + costThrough(target, at.stop, at.line, at.arriving, Heading.Across);
        if (cost < Infinity) open.add({ ...at, cost, end, before: at });
      }
      neighbours(at.stop, at.line).forEach((next) => {
        if (at.before && at.before.stop === next.stop && at.before.line === next.line) return;
        const through = costThrough(target, at.stop, at.line, at.arriving, next.heading); if (through === Infinity || next.cost === Infinity) return;
        const factor = sharedWays.has(wayKey(target, place, keyOf(next.stop, next.line))) ? SHARED_WAY_FACTOR : 1;
        open.add({ stop: next.stop, line: next.line, arriving: next.heading, cost: at.cost + through + next.cost * factor, start: at.start, before: at });
      });
    }
    return null;
  }
  function keepRoute(target, reached, { holderCell, targetCell }) {
    const places = [];
    for (let at = reached.before; at; at = at.before) places.unshift(at);
    places.forEach((place, index) => {
      const key = keyOf(place.stop, place.line), leaving = index + 1 < places.length ? places[index + 1].arriving : Heading.Across;
      if (!passing.has(key)) passing.set(key, []);
      passing.get(key).push({ target, arriving: place.arriving, bends: place.arriving !== leaving });
      if (index) sharedWays.add(wayKey(target, key, keyOf(places[index - 1].stop, places[index - 1].line)));
    });
    startPorts.add(portKey(holderCell, reached.start.stop, reached.start.side)); endPorts.set(portKey(targetCell, reached.end.stop, reached.end.side), target);
    return {
      start: { stop: reached.start.stop, side: reached.start.side }, end: { stop: reached.end.stop, side: reached.end.side },
      places: places.map(({ stop, line }) => ({ stop, gap: Math.floor(line / laneCount), lane: line % laneCount })),
    };
  }

  // The shortest first: the long ones then find their way around them.
  const distance = ({ holderCell, targetCell }) => Math.abs(holderCell.row - targetCell.row) + Math.abs(holderCell.column - targetCell.column);
  const order = links.map((link, index) => index).sort((one, other) => distance(links[one]) - distance(links[other]) || one - other);
  const routes = [];
  for (const index of order) {
    const found = shortestRoute(links[index], index); if (!found) return null;
    routes[index] = keepRoute(found.target, found.reached, links[index]);
  }
  return routes;
}
export { openPlaces, routesOfLinks, Side };
