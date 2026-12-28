// The findings shown while the Model tab shows the state alone (variables and parts): those of the model that are
// about actions, state functions and invariants are left out here, in the page; the graph keeps them all.
// The page has this code put in by build-review-app.py; node --test imports it.
var ModelFindingKind = Object.freeze({ Unclassified: 'modelUnclassified', CodeMissing: 'modelCodeMissing', InvariantWithoutTest: 'invariantWithoutTest' });
var MissingCode = Object.freeze({ NoItem: 'noItem', NoFile: 'noFile' });
var STATE_NODE_KINDS = Object.freeze(['variable', 'part']);
/** What the reader could not classify that can only be an action, a state function or an invariant. */
var FAULT_KINDS_OUTSIDE_STATE = Object.freeze(['undefinedInvariant', 'unfollowedNext', 'changeOutsideNext', 'constantWithoutKind']);

function counted(count, one, several) { return count + ' ' + (count === 1 ? one : several); }

function unclassifiedInState(finding, graph) {
  if (!graph.modelFaults) return finding;
  var faults = graph.modelFaults.filter(function (fault) { return FAULT_KINDS_OUTSIDE_STATE.indexOf(fault.kind) < 0; });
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
function codeMissingInState(finding, graph) {
  var evidence = [];
  graph.nodes.forEach(function (node) {
    if (STATE_NODE_KINDS.indexOf(node.kind) < 0 || node.status === 'removed') return;
    (node.code || []).forEach(function (codeReference) {
      if (codeReference.match === MissingCode.NoItem || codeReference.match === MissingCode.NoFile) evidence.push({ text: node.name + ': ' + whatIsMissing(codeReference), element: node.id });
    });
  });
  if (!evidence.length) return null;
  return Object.assign({}, finding, { text: 'The model names code that does not exist (' + counted(evidence.length, 'reference', 'references') + ').', element: evidence[0].element, evidence: evidence });
}

/** The findings of a graph without what they say of actions, state functions and invariants. */
function findingsOfState(graph) {
  return graph.findings.map(function (finding) {
    if (finding.kind === ModelFindingKind.InvariantWithoutTest) return null;
    if (finding.kind === ModelFindingKind.Unclassified) return unclassifiedInState(finding, graph);
    if (finding.kind === ModelFindingKind.CodeMissing) return codeMissingInState(finding, graph);
    return finding;
  }).filter(Boolean);
}
export { findingsOfState };
