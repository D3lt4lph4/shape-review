// What the sheet of a model element says of an action that looks before it acts: the guards of its steps and what
// holds each one, and whether an assumption is enforced by the code or taken on trust.
// The page has this code put in by build-review-app.py; node --test imports it.
var GuardRealisation = Object.freeze({ OwnMechanism: 'ownMechanism', CoveredByAssumption: 'coveredByAssumption', Nothing: 'nothing' });
var AssumptionStanding = Object.freeze({ Enforced: 'enforced by the code', OnTrust: 'taken on trust' });

/** The guards of an action; none for one that is not written in steps, and in a graph written before version 12. */
function guardsOf(action) { return action.inSteps ? action.inSteps.guards : []; }

/** How a guard is held, in a few words; what holds it stands after them. */
function howGuardIsHeld(guard) {
  if (guard.realisation === GuardRealisation.OwnMechanism) return 'held by its own mechanism';
  if (guard.realisation === GuardRealisation.CoveredByAssumption) return 'covered by';
  return guard.coveredBy ? 'nothing in the code holds it, nor enforces' : 'nothing in the code holds it';
}
function assumptionStanding(assumption) { return assumption.code && assumption.code.length ? AssumptionStanding.Enforced : AssumptionStanding.OnTrust; }

/** The elements of a kind that a link of `linkKind` leads from to the variable, in the order of the graph. */
function elementsLinkedToVariable(graph, variableId, elementKind, linkKind) {
  var fromIds = new Set(graph.links.filter(function (link) { return link.kind === linkKind && link.to === variableId; }).map(function (link) { return link.from; }));
  return graph.nodes.filter(function (node) { return node.kind === elementKind && fromIds.has(node.id); });
}
export { GuardRealisation, AssumptionStanding, guardsOf, howGuardIsHeld, assumptionStanding, elementsLinkedToVariable };
