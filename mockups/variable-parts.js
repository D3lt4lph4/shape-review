// What the class diagram of a variable shows (graph format, "The model"): the parts the variable
// holds, under each part those that its fields hold, and so on. The page has this code put in by
// build-review-app.py; node --test imports it.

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
 * hold hangs under the first of them, from the top down; under the others it is `isDrawnAbove`.
 */
function partsUnderVariable(variable, nodesById) {
  var drawnPartIds = new Set();
  function partsUnder(owner) {
    return partsHeldDirectly(owner).map(function (held) {
      var part = nodesById[held.partId], isDrawnAbove = drawnPartIds.has(held.partId);
      drawnPartIds.add(held.partId);
      return { part: part, multiplicities: held.multiplicities, isDrawnAbove: isDrawnAbove, partsUnder: isDrawnAbove ? [] : partsUnder(part) };
    });
  }
  return partsUnder(variable);
}

/** The set of a field as the TLA+ file writes it, with the signs of TLA+ in place of their spelling. */
function setInSigns(set) {
  return set.replace(/\\cup \{None\}/g, '∪ None').replace(/\\cup/g, '∪').replace(/\\in\b/g, '∈').replace(/->/g, '→');
}
export { partsUnderVariable, setInSigns };
