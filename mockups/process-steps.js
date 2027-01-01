// What the Processes tab draws of the processes of a graph (`processes`, graph format 17): for each, its statuses in
// the order a member reaches them, and one arrow for each pair of statuses that a step leads between, with the actions
// that take it. A step that creates leads from the start, which is no status. Where they stand: process-layout.js.
// The page has this code put in by build-review-app.py; node --test imports it.
import { ActorKind, actorsOf } from './http-contract-rows.js';

var ProcessStepKind = Object.freeze({ Creates: 'creates', Moves: 'moves' });

/** The statuses a step leads from; `null` stands for the start, where a member is not there yet. */
function statusesLeftBy(step) { return step.kind === ProcessStepKind.Creates ? [null] : step.from; }

/**
 * The statuses from left to right: those a step creates, then those reached from them, and so on, each group in the
 * order of the model. One that no member can come to is last.
 */
function statusesInReachedOrder(process) {
  function inModelOrder(statusNames) { return process.statuses.filter(function (statusName) { return statusNames.indexOf(statusName) >= 0; }); }
  function reachedBy(kind, fromStatuses) {
    return inModelOrder(process.steps.filter(function (step) {
      return step.kind === kind && statusesLeftBy(step).some(function (fromStatus) { return fromStatuses.indexOf(fromStatus) >= 0; });
    }).flatMap(function (step) { return step.to; }));
  }
  var reached = [], group = reachedBy(ProcessStepKind.Creates, [null]);
  while (group.length) {
    reached = reached.concat(group);
    group = reachedBy(ProcessStepKind.Moves, group).filter(function (statusName) { return reached.indexOf(statusName) < 0; });
  }
  var neverReached = process.statuses.filter(function (statusName) { return reached.indexOf(statusName) < 0; });
  return reached.concat(neverReached).map(function (statusName) { return { name: statusName, isNeverReached: neverReached.indexOf(statusName) >= 0 }; });
}

/**
 * The processes of a graph as they are drawn; none for a graph without any:
 *   [{ id, part, field, title, statuses: [{ name, isNeverReached }], arrows }]
 *   arrows  [{ id, fromStatus, toStatus, actions: [{ action, routes, actorNames }] }]
 * `part` and `action` are the nodes. `fromStatus` is null for what leads from the start. `routes` are those of the HTTP
 * contract, none for what only the program does; `actorNames` is then the word for the program.
 */
function processDiagrams(graph) {
  var nodesById = new Map(graph.nodes.map(function (node) { return [node.id, node]; }));
  var routes = graph.httpContract ? graph.httpContract.routes : [];
  function actionTaking(actionId) {
    var action = nodesById.get(actionId), actors = actorsOf(graph.actors || [], action);
    var isOfProgramOnly = actors.length > 0 && actors.every(function (actor) { return actor.kind === ActorKind.Program; });
    return {
      action: action, routes: routes.filter(function (route) { return route.element === actionId; }),
      actorNames: isOfProgramOnly ? [ActorKind.Program] : actors.map(function (actor) { return actor.name; })
    };
  }
  function diagramOf(process) {
    var part = nodesById.get(process.part), arrowsByEnds = new Map();
    process.steps.forEach(function (step) {
      statusesLeftBy(step).forEach(function (fromStatus) {
        step.to.forEach(function (toStatus) {
          var ends = JSON.stringify([fromStatus, toStatus]);
          if (!arrowsByEnds.has(ends)) arrowsByEnds.set(ends, { id: process.part + '.' + process.field + ' ' + ends, fromStatus: fromStatus, toStatus: toStatus, actionIds: new Set() });
          arrowsByEnds.get(ends).actionIds.add(step.action);
        });
      });
    });
    var arrows = Array.from(arrowsByEnds.values(), function (arrow) {
      return { id: arrow.id, fromStatus: arrow.fromStatus, toStatus: arrow.toStatus, actions: Array.from(arrow.actionIds, actionTaking) };
    });
    return { id: process.part + '.' + process.field, part: part, field: process.field, title: part.name + '.' + process.field, statuses: statusesInReachedOrder(process), arrows: arrows };
  }
  return (graph.processes || []).map(diagramOf);
}
export { ProcessStepKind, processDiagrams };
