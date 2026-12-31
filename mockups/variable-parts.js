// What the class diagram of a variable shows (graph format, "The model"): the parts the variable
// holds, under each part those that its fields hold, and so on. The page has this code put in by
// build-review-app.py; node --test imports it.
import { matchesAmong } from './links-between-parts.js';

/** What a variable holds itself, or a part through its fields: each part once, with how many of it each field says. */
function partsHeldDirectly(owner) {
  var heldParts = owner.fields ? owner.fields.flatMap(function (field) { return field.heldParts || []; }) : owner.heldParts || [];
  var multiplicitiesByPart = new Map();
  heldParts.forEach(function (heldPart) {
    if (!multiplicitiesByPart.has(heldPart.part)) multiplicitiesByPart.set(heldPart.part, new Set());
    multiplicitiesByPart.get(heldPart.part).add(heldPart.multiplicity);
  });
  return Array.from(multiplicitiesByPart, function (partAndMultiplicities) { return { partId: partAndMultiplicities[0], multiplicities: Array.from(partAndMultiplicities[1]) }; });
}

/**
 * The parts under a variable: [{ part, multiplicities, isDrawnAbove, partsUnder }]. A part that several
 * hold hangs under the first of them, from the top down; under the others it is `isDrawnAbove`. Variables drawn
 * together share `drawnPartIds`, the ids of the parts drawn so far.
 */
function partsUnderVariable(variable, nodesById, drawnPartIds = new Set()) {
  function partsUnder(owner) {
    return partsHeldDirectly(owner).map(function (held) {
      var part = nodesById[held.partId], isDrawnAbove = drawnPartIds.has(held.partId);
      drawnPartIds.add(held.partId);
      return { part: part, multiplicities: held.multiplicities, isDrawnAbove: isDrawnAbove, partsUnder: isDrawnAbove ? [] : partsUnder(part) };
    });
  }
  return partsUnder(variable);
}

/**
 * The lane beside the boxes in which each line between two fields runs, 0 next to the boxes: Map(link -> lane). The
 * arrows of the references to one part share a lane, found by the id of that part; a match has a lane of its own,
 * found by its id. Two lines in one lane never lie over each other, and the shortest run innermost. A link
 * to a part that is not drawn under the variable has no lane.
 */
function lanesOfLinks(placedParts, matches) {
  var placeOfPart = new Map(), placeOfField = new Map(), placesOfHolders = new Map(), placeCount = 0;
  (function count(parts) {
    parts.forEach(function (placed) {
      if (placed.isDrawnAbove) return;
      placeOfPart.set(placed.part.id, placeCount++);
      placed.part.fields.forEach(function (field) {
        var place = placeCount++;
        placeOfField.set(placed.part.id + '.' + field.name, place);
        (field.references || []).forEach(function (reference) {
          if (!placesOfHolders.has(reference.part)) placesOfHolders.set(reference.part, []);
          placesOfHolders.get(reference.part).push(place);
        });
      });
      count(placed.partsUnder);
    });
  })(placedParts);
  function stretchBetween(link, places) { return { link: link, first: Math.min.apply(null, places), last: Math.max.apply(null, places) }; }
  var stretches = Array.from(placesOfHolders).filter(function (partAndHolders) { return placeOfPart.has(partAndHolders[0]); }).map(function (partAndHolders) {
    return stretchBetween(partAndHolders[0], partAndHolders[1].concat(placeOfPart.get(partAndHolders[0])));
  }).concat(matchesAmong(matches, new Set(placeOfPart.keys())).map(function (match) {
    return stretchBetween(match.id, match.ends.map(function (end) { return placeOfField.get(end.part + '.' + end.field); }));
  })).sort(function (one, other) { return (one.last - one.first) - (other.last - other.first); });
  var stretchesByLane = [], laneOfLink = new Map();
  stretches.forEach(function (stretch) {
    var lane = 0;
    while ((stretchesByLane[lane] || []).some(function (other) { return stretch.first <= other.last && other.first <= stretch.last; })) lane++;
    (stretchesByLane[lane] = stretchesByLane[lane] || []).push(stretch); laneOfLink.set(stretch.link, lane);
  });
  return laneOfLink;
}

/** The set of a field as the TLA+ file writes it, with the signs of TLA+ in place of their spelling. */
function setInSigns(set) {
  return set.replace(/\\cup \{None\}/g, '∪ None').replace(/\\cup/g, '∪').replace(/\\in\b/g, '∈').replace(/->/g, '→');
}
export { partsHeldDirectly, partsUnderVariable, lanesOfLinks, setInSigns };
