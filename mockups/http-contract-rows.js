// What the Contract mode of the Model tab draws of the HTTP contract of a graph (graph format, "The HTTP contract"):
// the actors, and one row for each route with the element it comes from, then one for each action that only the
// program does, which has no route. What is not served is not drawn. Where a row stands: http-contract-layout.js.
// The page has this code put in by build-review-app.py; node --test imports it.
var ActorKind = Object.freeze({ Person: 'person', Service: 'service', Program: 'program' });
var HttpMethod = Object.freeze({ Get: 'GET', Post: 'POST', Put: 'PUT' });
var ContractElementKind = Object.freeze({ Action: 'action', Variable: 'variable', StateFunction: 'stateFunction' });
var ReasonWithoutRoute = Object.freeze({ NotServed: 'notServed', DoneByProgramOnly: 'doneByProgramOnly' });
var ContractWarningKind = Object.freeze({ SharedRoute: 'sharedRoute' });

/** The address without the id of one member: the routes of one resource have it in common. */
function resourceOf(route) { return route.address.replace(/\/\{id\}$/, ''); }

/** The routes with those of one resource side by side, each resource where its first route stands. */
function routesByResource(routes) {
  var routesOfResources = new Map();
  routes.forEach(function (route) {
    var resource = resourceOf(route);
    if (!routesOfResources.has(resource)) routesOfResources.set(resource, []);
    routesOfResources.get(resource).push(route);
  });
  return Array.from(routesOfResources.values()).flat();
}

/** Who does an action, in the order the actors are declared. */
function actorsOf(actors, element) {
  return actors.filter(function (actor) { return (element.actors || []).indexOf(actor.name) >= 0; });
}

/**
 * The contract as it is drawn, or null for a graph without one:
 *   { actors: [{ id, name, kind, sentence, place }],
 *     rows: [{ id, route, resource, element, actorIds, sharedRouteText }], faults }
 * `route` and `resource` are null in the row of an action that only the program does, `sharedRouteText` is null unless
 * another element gives the same route. `element` is the node; its actors that are not declared are left out.
 */
function httpContractRows(graph) {
  var contract = graph.httpContract; if (!contract) return null;
  var nodesById = new Map(graph.nodes.map(function (node) { return [node.id, node]; }));
  var actors = (graph.actors || []).map(function (actor) { return Object.assign({ id: 'actor:' + actor.name }, actor); });
  var sharedRouteWarnings = (contract.warnings || []).filter(function (warning) { return warning.kind === ContractWarningKind.SharedRoute; });
  function actorIdsOf(element) { return actorsOf(actors, element).map(function (actor) { return actor.id; }); }
  function rowOfRoute(route) {
    var element = nodesById.get(route.element), warning = sharedRouteWarnings.find(function (candidate) { return candidate.elements.indexOf(route.element) >= 0; });
    return { id: 'route:' + route.method + ' ' + route.address + ' ' + route.element, route: route, resource: resourceOf(route), element: element, actorIds: actorIdsOf(element), sharedRouteText: warning ? warning.text : null };
  }
  function rowWithoutRoute(elementWithoutRoute) {
    var element = nodesById.get(elementWithoutRoute.element);
    return { id: 'without route:' + element.id, route: null, resource: null, element: element, actorIds: actorIdsOf(element), sharedRouteText: null };
  }
  var doneByProgramOnly = (contract.elementsWithoutRoute || []).filter(function (elementWithoutRoute) { return elementWithoutRoute.reason === ReasonWithoutRoute.DoneByProgramOnly; });
  return { actors: actors, rows: routesByResource(contract.routes).map(rowOfRoute).concat(doneByProgramOnly.map(rowWithoutRoute)), faults: contract.faults || [] };
}
export { ActorKind, HttpMethod, ContractElementKind, actorsOf, httpContractRows };
