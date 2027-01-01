// The drawings that the pane of the model has, and the tab each is in. Only the state has two, one box after the other
// or all of them in one picture, between which the bar of the tab switches; a model that is not written in TLA+ has all
// its drawings in the one Model tab.
// The page has this code put in by build-review-app.py; node --test imports it.
import { ReviewTab } from './review-tab.js';

var ModelMode = Object.freeze({ ByVariable: 'byVariable', Full: 'full', Contract: 'contract', Processes: 'processes', Rules: 'rules' });
/** For each tab, its modes with the name each has on the switch. The first is the one it opens on. */
var MODE_NAMES_BY_TAB = Object.freeze({
  [ReviewTab.State]: Object.freeze({ [ModelMode.ByVariable]: 'One variable', [ModelMode.Full]: 'All' }),
  [ReviewTab.Contract]: Object.freeze({ [ModelMode.Contract]: 'Contract' }),
  [ReviewTab.Processes]: Object.freeze({ [ModelMode.Processes]: 'Processes' }),
  [ReviewTab.Rules]: Object.freeze({ [ModelMode.Rules]: 'Rules' }),
  [ReviewTab.Model]: Object.freeze({ [ModelMode.ByVariable]: 'By variable', [ModelMode.Full]: 'Full', [ModelMode.Rules]: 'Rules' })
});

function modesOfTab(tab) { return Object.keys(MODE_NAMES_BY_TAB[tab]); }
function tabOfMode(mode, isModelInTla) {
  if (!isModelInTla) return ReviewTab.Model;
  return [ReviewTab.State, ReviewTab.Contract, ReviewTab.Processes, ReviewTab.Rules].find(function (tab) { return modesOfTab(tab).indexOf(mode) >= 0; });
}
export { ModelMode, MODE_NAMES_BY_TAB, modesOfTab, tabOfMode };
