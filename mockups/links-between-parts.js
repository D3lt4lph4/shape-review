// The links between parts that are neither of them held by the other (graph format, "The model"): a reference, from
// a field to the part whose key it holds, which must exist; and a match, two fields that a state function compares
// and that may find nothing in each other. Both modes of the Model tab draw them, each kind in its own line.
// The page has this code put in by build-review-app.py; node --test imports it.
var LinkKind = Object.freeze({ Reference: 'reference', Match: 'match' });

/** Tells a match among the others, whichever variables its parts are reached from. */
function idOfMatch(match) { return match.ends.map(function (end) { return end.part + '.' + end.field; }).join(' ~ '); }

/** The matches between two parts that are both drawn, each pair of fields once: [{ id, ends, stateFunction }]. */
function matchesAmong(matches, drawnPartIds) {
  var matchesById = new Map();
  matches.forEach(function (match) {
    var id = idOfMatch(match), areDrawn = match.ends.every(function (end) { return drawnPartIds.has(end.part); });
    if (areDrawn && !matchesById.has(id)) matchesById.set(id, { id: id, ends: match.ends, stateFunction: match.comparisons[0].stateFunction });
  });
  return Array.from(matchesById.values());
}

/** What the field of a part is matched with: [{ id, end, stateFunction }], `end` being the other field. */
function matchesOfField(matches, partId, fieldName) {
  var found = new Map();
  matches.forEach(function (match) {
    match.ends.forEach(function (end, index) {
      if (end.part === partId && end.field === fieldName) found.set(idOfMatch(match), { id: idOfMatch(match), end: match.ends[1 - index], stateFunction: match.comparisons[0].stateFunction });
    });
  });
  return Array.from(found.values());
}

/**
 * The lines of the whole state between the parts drawn: [{ id, kind, holder, target, label, saidBy }]. `saidBy` is the
 * invariant or the state function a link rests on. A match has no direction: its `target` is the end that more
 * matches lead to, so that their lines can run together.
 */
function linksBetweenParts(drawnPartIds, nodesById, matches) {
  var references = Array.from(drawnPartIds).flatMap(function (partId) {
    return nodesById[partId].fields.flatMap(function (field) {
      return (field.references || []).filter(function (reference) { return drawnPartIds.has(reference.part); }).map(function (reference) {
        return { id: partId + '.' + field.name + ' → ' + reference.part + '.' + reference.field, kind: LinkKind.Reference, holder: partId, target: reference.part, label: field.name + (reference.optional ? ' 0..1' : ''), saidBy: reference.invariant };
      });
    });
  });
  var drawnMatches = matchesAmong(matches, drawnPartIds), matchCounts = new Map();
  drawnMatches.forEach(function (match) { match.ends.forEach(function (end) { matchCounts.set(end.part, (matchCounts.get(end.part) || 0) + 1); }); });
  return references.concat(drawnMatches.map(function (match) {
    var isFirstTheTarget = matchCounts.get(match.ends[0].part) > matchCounts.get(match.ends[1].part);
    var target = match.ends[isFirstTheTarget ? 0 : 1], holder = match.ends[isFirstTheTarget ? 1 : 0];
    return { id: match.id, kind: LinkKind.Match, holder: holder.part, target: target.part, label: holder.field + ' ~ ' + target.field, saidBy: match.stateFunction };
  }));
}
export { LinkKind, matchesAmong, matchesOfField, linksBetweenParts };
