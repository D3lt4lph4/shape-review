// The tabs of the review page, and which of them a graph has. A model written in TLA+ says what the system keeps, how
// it is reached, how what it keeps lives on and what must hold: each a question with a tab of its own. The code is then reached from the model,
// so that the map of the classes is not a tab. Any other graph has the map, and one tab for the model it may have.
// The page has this code put in by build-review-app.py; node --test imports it.

/** The values are those of `?tab=` in an address: `md`, `cs`, `om` and `fd` are in links already given away. */
var ReviewTab = Object.freeze({ Findings: 'fd', State: 'state', Contract: 'contract', Processes: 'processes', Rules: 'rules', Model: 'md', EntryPoints: 'cs', Map: 'om' });
var REVIEW_TAB_NAMES = Object.freeze({
  [ReviewTab.Findings]: 'Findings', [ReviewTab.State]: 'State', [ReviewTab.Contract]: 'Contract', [ReviewTab.Processes]: 'Processes', [ReviewTab.Rules]: 'Rules',
  [ReviewTab.Model]: 'Model', [ReviewTab.EntryPoints]: 'Entry points', [ReviewTab.Map]: 'Map'
});
var MODEL_TABS = Object.freeze([ReviewTab.State, ReviewTab.Contract, ReviewTab.Processes, ReviewTab.Rules, ReviewTab.Model]);

function isModelTab(tab) { return MODEL_TABS.indexOf(tab) >= 0; }

/**
 * Whether the graph has a model written in TLA+ and not in `model.toml`: only the first has a contract, and only its
 * elements say how far they are verified (graph format, "Without TLA+ files").
 */
function statesModelInTla(graph) {
  return graph.nodes.some(function (node) { return node.kind === 'model'; })
    && Boolean(graph.httpContract || graph.nodes.some(function (node) { return node.models && node.cover; }));
}

/** The tabs offered, from left to right; `modelTabs` are those of the model that have something to draw. */
function tabsOffered(modelTabs, isModelInTla) {
  return [ReviewTab.Findings].concat(modelTabs, ReviewTab.EntryPoints, isModelInTla ? [] : ReviewTab.Map);
}

/**
 * The tab that stands for the one asked for, or null when none does. The model tabs stand for each other: a link to
 * the Model tab opens a graph that has State in its place, and stays where it is when it is there already.
 */
function tabStandingFor(wantedTab, offeredTabs, shownTab) {
  if (offeredTabs.indexOf(wantedTab) >= 0) return wantedTab;
  if (!isModelTab(wantedTab)) return null;
  if (isModelTab(shownTab) && offeredTabs.indexOf(shownTab) >= 0) return shownTab;
  return offeredTabs.find(isModelTab) || null;
}
export { ReviewTab, REVIEW_TAB_NAMES, isModelTab, statesModelInTla, tabsOffered, tabStandingFor };
