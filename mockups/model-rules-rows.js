// What the drawing of the rules shows: one row for each rule of a model with the variables it reads and what
// covers it. A rule is an invariant, or what must happen sooner or later (graph format, "The model"). What covers a
// rule is a check of TLC, a test that states it or the code that enforces it; the `cover` of the graph says only the
// strongest of them, and says `tested` also of a test that is not there. Where a row stands: model-rules-layout.js.
// The page has this code put in by build-review-app.py; node --test imports it.
import { Cover } from './cover.js';
import { missingCodeText } from './missing-code.js';
import { ModelLinkKind } from './model-link-kind.js';

var RuleKind = Object.freeze({ Invariant: 'invariant', Eventually: 'eventually' });
var RuleStatus = Object.freeze({ Removed: 'removed' });
var RuleCoverKind = Object.freeze({ StateCheck: 'stateCheck', KeptByRun: 'keptByRun', Test: 'test', Code: 'code' });
var RULE_COVER_LABELS = Object.freeze({
  [RuleCoverKind.StateCheck]: 'TLC', [RuleCoverKind.KeptByRun]: 'TLC · kept by the run', [RuleCoverKind.Test]: 'test', [RuleCoverKind.Code]: 'code'
});

/** A file without its folders: what a small box has room for. */
function withoutFolders(path) { return path.replace(/^.*\//, ''); }

/** A reference `file::name` as a box writes it: the name first, then the file; a reference to a whole file is its name. */
function nameAndFileOf(reference) {
  var pathAndNames = reference.split('::'), fileName = withoutFolders(pathAndNames[0]), nameInFile = pathAndNames.slice(1).join('::');
  return nameInFile ? { name: nameInFile, fileName: fileName } : { name: fileName, fileName: null };
}

/**
 * The runs that keep a rule are one cover, with its control runs: the same model with what makes the rule true taken
 * away, which is expected to fail. A control run says that this check is not true by accident; alone it covers nothing.
 */
function coversOfRuns(rule) {
  var keptByRuns = rule.keptByRuns || []; if (!keptByRuns.length) return [];
  return [{ kind: RuleCoverKind.KeptByRun, name: keptByRuns.map(withoutFolders).join(', '), fileName: null, runPaths: keptByRuns, controlRunPaths: rule.brokenByRuns || [], codeReference: null, missingText: null }];
}
function ruleCoversOf(rule) {
  function coverOfReference(kind) {
    return function (codeReference) { return Object.assign({ kind: kind, runPaths: [], controlRunPaths: [], codeReference: codeReference, missingText: missingCodeText(codeReference.match) }, nameAndFileOf(codeReference.reference)); };
  }
  // The graph does not say which run checks an invariant; it names the runs of what must happen sooner or later.
  var isCheckedInEveryState = rule.kind === RuleKind.Invariant && rule.cover === Cover.Checked;
  var stateChecks = isCheckedInEveryState ? [{ kind: RuleCoverKind.StateCheck, name: 'checked in every reached state', fileName: null, runPaths: [], controlRunPaths: [], codeReference: null, missingText: null }] : [];
  return stateChecks.concat(
    coversOfRuns(rule), (rule.statedBy || []).map(coverOfReference(RuleCoverKind.Test)), (rule.code || []).map(coverOfReference(RuleCoverKind.Code))
  ).map(function (ruleCover, index) { return Object.assign({ id: 'cover:' + rule.id + '#' + index, rule: rule }, ruleCover); });
}
/** A test or code that is not there covers nothing. */
function doesCover(ruleCover) { return !ruleCover.missingText; }

/**
 * The rules of a model as they are drawn, the invariants first, or null for a model without a rule:
 *   { rows: [{ id, rule, readVariables, ruleCovers, isNotCovered }] }
 * `readVariables` are the nodes of the variables the rule reads, in the order of the graph. `ruleCovers` is
 * [{ id, kind, rule, name, fileName, runPaths, controlRunPaths, codeReference, missingText }]: the paths are none but
 * for the runs, `codeReference` is null but for a test or code, and `fileName` but where `name` is what a file holds.
 * A rule that several models share is one of each. A removed rule needs no cover.
 */
function modelRulesRows(graph, model) {
  function rowOf(rule) {
    var isRemoved = rule.status === RuleStatus.Removed, ruleCovers = ruleCoversOf(rule);
    var readLinks = graph.links.filter(function (link) { return link.kind === ModelLinkKind.Reads && link.from === rule.id && (isRemoved || link.status !== RuleStatus.Removed); });
    var readVariableIds = new Set(readLinks.map(function (link) { return link.to; }));
    var readVariables = graph.nodes.filter(function (node) { return readVariableIds.has(node.id); });
    return { id: rule.id, rule: rule, readVariables: readVariables, ruleCovers: ruleCovers, isNotCovered: !isRemoved && !ruleCovers.some(doesCover) };
  }
  var rows = Object.values(RuleKind).flatMap(function (ruleKind) {
    return graph.nodes.filter(function (node) { return node.kind === ruleKind && node.models.indexOf(model.id) >= 0; }).map(rowOf);
  });
  return rows.length ? { rows: rows } : null;
}
export { RuleKind, RuleStatus, RuleCoverKind, RULE_COVER_LABELS, modelRulesRows };
