// What the Contract tab draws of the HTTP contract of a graph (graph format, "The HTTP contract"):
// the actors, one route for each method, address and query, and one row for each element behind a route (what it comes
// from, then what only joins it), then one for each action that only the program does, which has no route. What is not
// served is not drawn. Where all of it stands: http-contract-layout.js.
// The page has this code put in by build-review-app.py; node --test imports it.
var ActorKind = Object.freeze({ Person: 'person', Service: 'service', Program: 'program' });
var HttpMethod = Object.freeze({ Get: 'GET', Post: 'POST', Put: 'PUT', Patch: 'PATCH', Delete: 'DELETE' });
var ContractElementKind = Object.freeze({ Action: 'action', Variable: 'variable', StateFunction: 'stateFunction' });
var ReasonWithoutRoute = Object.freeze({ NotServed: 'notServed', DoneByProgramOnly: 'doneByProgramOnly' });
var ContractWarningKind = Object.freeze({ SharedRoute: 'sharedRoute' });

/** The address without the id of one member: the routes of one resource have it in common. */
function resourceOf(address) { return address.replace(/\/\{id\}$/, ''); }

/** An address as it is written, with its query where it has one. */
function addressWithQuery(route) { return route.address + (route.query ? '?' + route.query : ''); }

/** The members of a list under the key each has, each key where its first member stands. */
function groupedBy(members, keyOf) {
  var groups = new Map();
  members.forEach(function (member) {
    var key = keyOf(member);
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(member);
  });
  return Array.from(groups.values());
}

/**
 * The routes of one resource, each a list of listed routes, with every read of a selection (a route with a query) moved
 * directly under the read of the whole list, where that is served.
 */
function selectionsUnderTheirList(drawnRoutes) {
  function isRead(drawnRoute) { return drawnRoute[0].method === HttpMethod.Get; }
  function isSelectionOf(listRoute, drawnRoute) { return isRead(drawnRoute) && Boolean(drawnRoute[0].query) && drawnRoute[0].address === listRoute[0].address; }
  function isList(drawnRoute) { return isRead(drawnRoute) && !drawnRoute[0].query; }
  return drawnRoutes.filter(function (drawnRoute) {
    return !drawnRoutes.some(function (listRoute) { return isList(listRoute) && isSelectionOf(listRoute, drawnRoute); });
  }).flatMap(function (drawnRoute) {
    return [drawnRoute].concat(isList(drawnRoute) ? drawnRoutes.filter(function (candidate) { return isSelectionOf(drawnRoute, candidate); }) : []);
  });
}

/**
 * The routes the graph lists, one for each element, put together where method, address and query are the same: a list for
 * each route that is drawn. Those of one resource stand side by side.
 */
function listedRoutesByDrawnRoute(listedRoutes) {
  return groupedBy(listedRoutes, function (listedRoute) { return resourceOf(listedRoute.address); }).flatMap(function (listedRoutesOfResource) {
    return selectionsUnderTheirList(groupedBy(listedRoutesOfResource, function (listedRoute) { return listedRoute.method + ' ' + addressWithQuery(listedRoute); }));
  });
}

/** Who does an action, or who reads what is served, in the order the actors are declared. */
function actorsOf(actors, element) {
  var actorNames = element.actors || element.readers || [];
  return actors.filter(function (actor) { return actorNames.indexOf(actor.name) >= 0; });
}

/**
 * The contract as it is drawn, or null for a graph without one:
 *   { actors: [{ id, name, kind, sentence, place }],
 *     routes: [{ id, method, address, query, resource, actorIds, sharedRouteText }],
 *     rows: [{ id, route, element, isJoined, actorIds, isAlsoDoneByProgram, actorNamesOnBox }], faults }
 * `query` is null for a route without one. A row with `isJoined` is an element the route does not come from: it gives one
 * record per member, which travels with the member on both reads of its collection.
 * A row is an element; `route` is the one of `routes` it stands behind, null for an action that only the program does.
 * The rows of one route follow each other. `element` is the node; its actors that are not declared are left out.
 * `actorIds` of a row are those who do or read its element, and where there is a route, a line leads to it from each
 * actor of one of its rows. Where a person or a service does an action, the program does not call its route: it has no
 * line, and `isAlsoDoneByProgram` says that it does the action too. `actorNamesOnBox` are the names the box of the
 * element has to say, none where the lines say them: they are said where the route has an actor the element has not.
 * `sharedRouteText` is null unless a warning says that several elements give the route.
 */
function httpContractRows(graph) {
  var contract = graph.httpContract; if (!contract) return null;
  var nodesById = new Map(graph.nodes.map(function (node) { return [node.id, node]; }));
  var actors = (graph.actors || []).map(function (actor) { return Object.assign({ id: 'actor:' + actor.name }, actor); });
  var sharedRouteWarnings = (contract.warnings || []).filter(function (warning) { return warning.kind === ContractWarningKind.SharedRoute; });
  function whoIsDrawnReaching(element) {
    var actorsOfElement = actorsOf(actors, element), callers = actorsOfElement.filter(function (actor) { return actor.kind !== ActorKind.Program; });
    var isAlsoDoneByProgram = callers.length > 0 && callers.length < actorsOfElement.length;
    return { actorIds: (isAlsoDoneByProgram ? callers : actorsOfElement).map(function (actor) { return actor.id; }), isAlsoDoneByProgram: isAlsoDoneByProgram };
  }
  function rowOf(id, route, elementId, isJoined) {
    var element = nodesById.get(elementId);
    return Object.assign({ id: id, route: route, element: element, isJoined: isJoined, actorNamesOnBox: [] }, whoIsDrawnReaching(element));
  }
  function routeWithRows(listedRoutes) {
    var method = listedRoutes[0].method, address = listedRoutes[0].address, query = listedRoutes[0].query || null;
    var sourceIds = listedRoutes.map(function (listedRoute) { return listedRoute.element; });
    var joinedIds = Array.from(new Set(listedRoutes.flatMap(function (listedRoute) { return listedRoute.joinedElements || []; })));
    // A collection is read at two addresses, so a warning is about this route only where it has all the elements named.
    var warning = sharedRouteWarnings.find(function (candidate) { return candidate.elements.every(function (elementId) { return sourceIds.indexOf(elementId) >= 0; }); });
    var route = { id: 'route:' + method + ' ' + addressWithQuery(listedRoutes[0]), method: method, address: address, query: query, resource: resourceOf(address), actorIds: [], sharedRouteText: warning ? warning.text : null };
    var rows = sourceIds.map(function (elementId) { return rowOf(route.id + ' ' + elementId, route, elementId, false); })
      .concat(joinedIds.map(function (elementId) { return rowOf(route.id + ' ' + elementId, route, elementId, true); }));
    route.actorIds = actors.map(function (actor) { return actor.id; }).filter(function (actorId) { return rows.some(function (row) { return row.actorIds.indexOf(actorId) >= 0; }); });
    rows.forEach(function (row) {
      if (row.actorIds.length < route.actorIds.length) row.actorNamesOnBox = actors.filter(function (actor) { return row.actorIds.indexOf(actor.id) >= 0; }).map(function (actor) { return actor.name; });
    });
    return { route: route, rows: rows };
  }
  var routesWithRows = listedRoutesByDrawnRoute(contract.routes).map(routeWithRows);
  var doneByProgramOnly = (contract.elementsWithoutRoute || []).filter(function (elementWithoutRoute) { return elementWithoutRoute.reason === ReasonWithoutRoute.DoneByProgramOnly; });
  var rowsWithoutRoute = doneByProgramOnly.map(function (elementWithoutRoute) { return rowOf('without route:' + elementWithoutRoute.element, null, elementWithoutRoute.element, false); });
  return {
    actors: actors, routes: routesWithRows.map(function (routeWithItsRows) { return routeWithItsRows.route; }),
    rows: routesWithRows.flatMap(function (routeWithItsRows) { return routeWithItsRows.rows; }).concat(rowsWithoutRoute), faults: contract.faults || []
  };
}
export { ActorKind, HttpMethod, ContractElementKind, actorsOf, addressWithQuery, httpContractRows };
