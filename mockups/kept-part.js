// A variable that holds one part is that part, kept under a name: `syncRuns` is many of `SyncRun`. The state draws the
// two as one box, named after the part, which says how it is kept; the sheet of either tells of both. A variable that
// holds no part, or several, has a box of its own.
// The page has this code put in by build-review-app.py; node --test imports it.
import { partsHeldDirectly } from './variable-parts.js';

var StateElementKind = Object.freeze({ Variable: 'variable', Part: 'part' });
var StateElementStatus = Object.freeze({ Changed: 'changed' });
var PART_COUNT_NAMES = Object.freeze({ one: 'one', optional: 'one or none', many: 'many' });

/** How a part is kept, with how many of it unless that is one: `kept as syncRuns, many`. */
function keptAsText(variable, multiplicities) {
  var counts = multiplicities.map(function (multiplicity) { return PART_COUNT_NAMES[multiplicity]; }).filter(function (count) { return count !== PART_COUNT_NAMES.one; });
  return ['kept as ' + variable.name].concat(counts).join(', ');
}

/** The one part that a variable holds: { variable, part, keptAs }, or null when it holds none or several. */
function keptPartOfVariable(variable, nodesById) {
  var partsHeld = partsHeldDirectly(variable); if (partsHeld.length !== 1) return null;
  return { variable: variable, part: nodesById[partsHeld[0].partId], keptAs: keptAsText(variable, partsHeld[0].multiplicities) };
}

/** The same for a variable or for the part itself: when several variables keep the part, with the first of them. */
function keptPartOf(element, nodesById) {
  if (element.kind === StateElementKind.Variable) return keptPartOfVariable(element, nodesById);
  if (element.kind !== StateElementKind.Part) return null;
  return Object.values(nodesById).filter(function (node) { return node.kind === StateElementKind.Variable; })
    .map(function (variable) { return keptPartOfVariable(variable, nodesById); })
    .find(function (keptPart) { return keptPart && keptPart.part.id === element.id; }) || null;
}

/** What two elements drawn as one have of a field, each value once. */
function valuesOfBoth(keptPart, fieldName) {
  return Array.from(new Set([keptPart.variable[fieldName], keptPart.part[fieldName]].filter(Boolean)));
}
function statusOfBoth(keptPart) { return keptPart.variable.status === keptPart.part.status ? keptPart.part.status : StateElementStatus.Changed; }

/**
 * What the box of a kept part shows, in place of a node, or null when the variable has a box of its own. It has the id
 * of the variable, which is what actions, routes and rules lead to.
 */
function boxOfKeptPart(variable, nodesById) {
  var keptPart = keptPartOfVariable(variable, nodesById); if (!keptPart) return null;
  return { id: variable.id, name: keptPart.part.name, keptAs: keptPart.keptAs, cover: valuesOfBoth(keptPart, 'cover').join(', '), status: statusOfBoth(keptPart), part: keptPart.part };
}
export { PART_COUNT_NAMES, keptPartOf, boxOfKeptPart, valuesOfBoth, statusOfBoth };
