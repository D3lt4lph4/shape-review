// What joins the parts of the review page: its tabs, starting each of them on a graph, and the calls from one part to
// another, all on the one object RV. Which tabs a graph has: review-tab.js.
// The page has this code put in, before that of every tab, by build-review-app.py.
var RV = (function () {
  var RV = {}, scrollByTab = {}, shownTab = ReviewTab.Findings, offeredTabs = [ReviewTab.Findings], isModelInTla = false, isFirstGraph = true, addressParameters = new URLSearchParams(location.search);
  // The tabs of a model in TLA+ are drawn in one pane, as is the one tab of any other.
  var PANE_IDS = {
    [ReviewTab.Findings]: 'rv-fd', [ReviewTab.State]: 'rv-md', [ReviewTab.Contract]: 'rv-md', [ReviewTab.Processes]: 'rv-md', [ReviewTab.Rules]: 'rv-md',
    [ReviewTab.Model]: 'rv-md', [ReviewTab.EntryPoints]: 'rv-cs', [ReviewTab.Map]: 'rv-om'
  };
  var tabStrip = document.querySelector('.rv-tabs');
  var tabButtons = Object.values(ReviewTab).map(function (tab) {
    var button = document.createElement('button'); button.dataset.tab = tab; button.textContent = REVIEW_TAB_NAMES[tab]; button.onclick = function () { RV.tab(tab); };
    return tabStrip.appendChild(button);
  });
  // On a wide screen the findings are always there beside the other tabs, so they are never the tab shown.
  var wideScreen = window.matchMedia('(min-width: 1100px)');

  function markTabs() {
    tabButtons.forEach(function (button) {
      button.hidden = offeredTabs.indexOf(button.dataset.tab) < 0; button.setAttribute('aria-pressed', String(button.dataset.tab === shownTab));
    });
  }
  function offerTabs() { offeredTabs = tabsOffered(RV.modelTabs(), isModelInTla); markTabs(); }
  /** Leaves a tab that the graph does not have. */
  function settle() {
    if (offeredTabs.indexOf(shownTab) < 0) RV.tab(tabStandingFor(shownTab, offeredTabs, shownTab) || ReviewTab.Findings);
    if (wideScreen.matches && shownTab === ReviewTab.Findings) RV.tab(offeredTabs.find(isModelTab) || ReviewTab.Map);
  }
  if (wideScreen.addEventListener) wideScreen.addEventListener('change', settle);
  document.body.classList.add('rv-listing');

  RV.hasTab = function (tab) { return offeredTabs.indexOf(tab) >= 0; };
  /** Shows a tab, or the one that stands for it; nothing happens where the graph has neither. */
  RV.tab = function (wantedTab) {
    var tab = tabStandingFor(wantedTab, offeredTabs, shownTab);
    if (!tab || tab === shownTab) return;
    scrollByTab[shownTab] = window.scrollY; shownTab = tab;
    new Set(Object.values(PANE_IDS)).forEach(function (paneId) { document.getElementById(paneId).className = paneId === PANE_IDS[tab] ? '' : 'off'; });
    markTabs();
    if (tab === ReviewTab.Map) { RV.mapShown(); return; }
    if (isModelTab(tab)) RV.modelTabShown(tab);
    window.scrollTo(0, scrollByTab[tab] || 0);
  };
  /** Another model of the same graph is shown, which may have other tabs. */
  RV.modelChanged = function () { offerTabs(); settle(); };
  window.addEventListener('resize', function () { if (RV.omResize) RV.omResize(); if (RV.modelsShown) RV.modelsShown(); });

  // Starts every tab on one graph file's text and its map layout (or null); the tab shown stays.
  // The models belong to no project: they are drawn from the whole graph.
  RV.show = function (text, layout, wholeGraph) {
    scrollByTab = {}; window.scrollTo(0, 0);
    var graph = JSON.parse(text), mapLayout = null; try { mapLayout = layout ? JSON.parse(layout) : null; } catch (error) { mapLayout = null; }
    // The model first: the other parts offer a way to the map only where it is a tab.
    isModelInTla = statesModelInTla(wholeGraph); RV.startModels(wholeGraph); offerTabs();
    RV.startFindings(graph); RV.startMap(graph, mapLayout, text);
    RV.startCs(JSON.parse(text));  // the call-stack part adds to the objects it reads: its own copy
    settle();
    if (isModelTab(shownTab)) RV.modelTabShown(shownTab);
  };
  function followAddress() {
    var tracedClass = addressParameters.get('trace'), wantedTab = addressParameters.get('tab');
    if (tracedClass && RV.hasTab(ReviewTab.Map)) RV.showStackOnMap(tracedClass === '1' ? null : 'cls:' + tracedClass);
    else if (tracedClass) RV.tab(ReviewTab.EntryPoints);
    else if (wantedTab) RV.tab(wantedTab);
  }
  RV.loaded = function () {
    if (!isFirstGraph) return; isFirstGraph = false;
    setTimeout(followAddress, 0);
  };
  return RV;
})();
