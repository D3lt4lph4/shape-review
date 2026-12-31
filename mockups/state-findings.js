// The findings that the page shows: those of the model that are about what the Model tab does not draw, its actions and
// state functions, are left out here, in the page; the graph keeps them all. Shown are those of the state (variables
// and parts), of the rules (invariants, and what must happen sooner or later), and of what holds the guards of the
// actions, which the sheet of an action says.
// The page has this code put in by build-review-app.py; node --test imports it.
import { MissingCode } from './missing-code.js';
import { guardsOf } from './what-holds-a-guard.js';
import { RuleKind } from './model-rules-rows.js';

var ModelFindingKind = Object.freeze({ Unclassified: 'modelUnclassified', CodeMissing: 'modelCodeMissing' });
var STATE_NODE_KINDS = Object.freeze(['variable', 'part']);
/** What the reader could not classify that can only be an action, a state function or an invariant that is not there. */
var FAULT_KINDS_NOT_DRAWN = Object.freeze(['undefinedInvariant', 'unfollowedNext', 'changeOutsideNext', 'constantWithoutKind']);

function counted(count, one, several) { return count + ' ' + (count === 1 ? one : several); }

function unclassifiedInState(finding, graph) {
  if (!graph.modelFaults) return finding;
  var faults = graph.modelFaults.filter(function (fault) { return FAULT_KINDS_NOT_DRAWN.indexOf(fault.kind) < 0; });
  if (!faults.length) return null;
  return Object.assign({}, finding, {
    text: 'The TLA+ model holds ' + counted(faults.length, 'thing', 'things') + ' that could not be classified.',
    evidence: faults.map(function (fault) { return { text: fault.place.file + ':' + fault.place.line + ': ' + fault.text }; }),
  });
}
function whatIsMissing(codeReference) {
  var pathAndItem = codeReference.reference.split('::');
  if (codeReference.match === MissingCode.NoItem) return 'no ' + pathAndItem.slice(1).join('::') + ' in ' + pathAndItem[0];
  return 'no file ' + pathAndItem[0];
}
/** The code and the tests that a node names for what the tab tells of it. */
function shownReferences(node) {
  if (STATE_NODE_KINDS.indexOf(node.kind) >= 0) return node.code || [];
  if (Object.values(RuleKind).indexOf(node.kind) >= 0) return (node.code || []).concat(node.statedBy || []);
  if (node.kind === 'assumption') return (node.code || []).concat(node.testedBy || []);
  if (node.kind === 'action') return guardsOf(node).flatMap(function (guard) { return (guard.code || []).concat(guard.testedBy || []); });
  return [];
}
function codeMissingInState(finding, graph) {
  var evidence = [];
  graph.nodes.forEach(function (node) {
    if (node.status === 'removed') return;
    shownReferences(node).forEach(function (codeReference) {
      if (codeReference.match === MissingCode.NoItem || codeReference.match === MissingCode.NoFile) evidence.push({ text: (node.name || node.sentence) + ': ' + whatIsMissing(codeReference), element: node.id });
    });
  });
  if (!evidence.length) return null;
  return Object.assign({}, finding, { text: 'The model names code that does not exist (' + counted(evidence.length, 'reference', 'references') + ').', element: evidence[0].element, evidence: evidence });
}

/** The findings of a graph without what they say of what the Model tab does not draw. */
function findingsOfState(graph) {
  return graph.findings.map(function (finding) {
    if (finding.kind === ModelFindingKind.Unclassified) return unclassifiedInState(finding, graph);
    if (finding.kind === ModelFindingKind.CodeMissing) return codeMissingInState(finding, graph);
    return finding;
  }).filter(Boolean);
}
export { findingsOfState };
