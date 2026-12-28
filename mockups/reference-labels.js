// Where the name on each arrow of the whole state stands: on a stretch of its way that no other arrow
// uses, in a lane where it covers no other name and no other arrow. The ways are those of reference-routes.js.

const LANE_ENDS_GAP = 4, MIDDLE_STEP = 2;
const COVERS_ARROW_COST = 100, COVERS_HOLDS_LINE_COST = 30, STANDS_ACROSS_COST = 15, NEW_LANE_COST = 10, COST_PER_PIXEL_FROM_MIDDLE = 0.05, COST_PER_PLACE_FROM_HOLDER = 0.2;

/** Every step of every way: which reference makes it, and where. */
function stepsOf(routes) {
  return routes.flatMap((route, reference) => route.places.slice(1).map((place, index) => ({ reference, from: route.places[index], to: place })));
}
function stepKey({ from, to }) { return [from, to].map(({ stop, gap, lane }) => [stop, gap, lane].join()).sort().join('|'); }
function laneKey({ gap, lane }) { return gap + ',' + lane; }

/**
 * Where the labels stand, in the order of the routes: { places, covering }. A place is { gap, lane, middle }, or null
 * when a label has none; `covering` holds the references whose label has no place clear of the other arrows.
 */
function placesOfLabels(routes, labelWidths, { stops, width, holdsLines }) {
  const steps = stepsOf(routes), usersOfStep = new Map();
  steps.forEach((step) => { const key = stepKey(step); if (!usersOfStep.has(key)) usersOfStep.set(key, new Set()); usersOfStep.get(key).add(step.reference); });
  const alongLane = new Map(), acrossLane = new Map();     // the stretches in a lane; the arrows that go through it
  const addTo = (map, key, value) => { if (!map.has(key)) map.set(key, []); map.get(key).push(value); };
  steps.forEach(({ reference, from, to }) => {
    const x1 = stops[from.stop].x, x2 = stops[to.stop].x;
    if (x1 === x2) [from, to].forEach((place) => addTo(acrossLane, laneKey(place), { reference, x: x1 }));
    else addTo(alongLane, laneKey(from), { reference, left: Math.min(x1, x2), right: Math.max(x1, x2) });
  });
  const labels = [];
  const isOwn = (step) => usersOfStep.get(stepKey(step)).size === 1;

  /** The stretches of a way where the label may stand: { gap, lane, middle, isAcross, placesFromHolder }. */
  function stretchesOf(route, reference) {
    const own = steps.map((step) => step).filter((step) => step.reference === reference), stretches = [];
    let run = null;
    own.forEach((step, index) => {
      const isAcross = step.from.stop === step.to.stop;
      if (isAcross || !isOwn(step)) run = null;
      else if (run) run.last = step.to;
      else { run = { first: step.from, last: step.to, placesFromHolder: index }; stretches.push(run); }
    });
    const along = stretches.map(({ first, last, placesFromHolder }) => ({ gap: first.gap, lane: first.lane, middle: (stops[first.stop].x + stops[last.stop].x) / 2, isAcross: false, placesFromHolder }));
    const across = route.places.flatMap((place, index) => {
      const touching = [own[index - 1], own[index]].filter(Boolean);
      const isStraight = touching.every((step) => step.from.stop === step.to.stop && isOwn(step));
      return isStraight ? [{ gap: place.gap, lane: place.lane, middle: stops[place.stop].x, isAcross: true, placesFromHolder: index }] : [];
    });
    return along.concat(across);
  }
  function costAt(reference, stretch, middle) {
    const left = middle - labelWidths[reference] / 2, right = middle + labelWidths[reference] / 2, lane = laneKey(stretch);
    const touches = (otherLeft, otherRight) => otherLeft < right + LANE_ENDS_GAP && left - LANE_ENDS_GAP < otherRight;
    if (left < 0 || right > width) return Infinity;
    if (labels.some((label) => label && laneKey(label) === lane && touches(label.middle - label.width / 2, label.middle + label.width / 2))) return Infinity;
    if ((alongLane.get(lane) || []).some((other) => other.reference !== reference && touches(other.left, other.right))) return Infinity;
    const arrowsCovered = new Set((acrossLane.get(lane) || []).filter((other) => other.reference !== reference && touches(other.x, other.x)).map((other) => other.reference)).size;
    const trunksCovered = holdsLines.trunks.filter((trunk) => trunk.gap === stretch.gap && touches(trunk.x, trunk.x)).length;
    const railsCovered = holdsLines.rails.filter((rail) => rail.firstGap < stretch.gap && stretch.gap <= rail.lastGap && touches(rail.x, rail.x)).length;
    return arrowsCovered * COVERS_ARROW_COST + (trunksCovered + railsCovered) * COVERS_HOLDS_LINE_COST + (stretch.isAcross ? STANDS_ACROSS_COST : 0)
      + (alongLane.has(lane) || labels.some((label) => label && laneKey(label) === lane) ? 0 : NEW_LANE_COST)
      + Math.abs(middle - stretch.middle) * COST_PER_PIXEL_FROM_MIDDLE + stretch.placesFromHolder * COST_PER_PLACE_FROM_HOLDER;
  }
  const covering = [];
  routes.forEach((route, reference) => {
    let best = null;
    stretchesOf(route, reference).forEach((stretch) => {
      // The arrow goes through its label: never further from the middle of the stretch than half of it.
      const reach = labelWidths[reference] / 2 - LANE_ENDS_GAP;
      for (let shift = -Math.floor(reach / MIDDLE_STEP) * MIDDLE_STEP; shift <= reach; shift += MIDDLE_STEP) {
        const cost = costAt(reference, stretch, stretch.middle + shift);
        if (cost < Infinity && (!best || cost < best.cost)) best = { cost, gap: stretch.gap, lane: stretch.lane, middle: stretch.middle + shift, width: labelWidths[reference] };
      }
    });
    labels.push(best);
    if (!best || best.cost >= COVERS_ARROW_COST) covering.push(reference);
  });
  return { places: labels.map((label) => label && { gap: label.gap, lane: label.lane, middle: label.middle, width: label.width }), covering };
}
export { placesOfLabels };
