// The tabs of the page: which a graph has, what a link to one opens, and what is left without a map:
// node --test mockups/test/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { ReviewTab, statesModelInTla, tabsOffered, tabStandingFor } from '../review-tab.js';
import { startReviewPage } from './review-page.mjs';

const readGraph = (name) => JSON.parse(fs.readFileSync(new URL('fixtures/' + name, import.meta.url), 'utf8'));
const toolShed = readGraph('tool-shed.json'), lendingRules = readGraph('lending-rules.json'), modelInToml = readGraph('functional-model.json'), withoutModel = readGraph('sample-v3.json');
const isRule = (node) => node.kind === 'invariant' || node.kind === 'eventually';
const modesOf = (page) => page.bar.all('button').filter((button) => button.dataset.mode).map((button) => button.textContent);
const pressMode = (page, name) => page.bar.all('button').find((button) => button.textContent === name).onclick();

test('a model in TLA+ is told by its contract, or by what it says of its cover', () => {
  assert.deepEqual([toolShed, lendingRules, modelInToml, withoutModel].map(statesModelInTla), [true, true, false, false]);
  assert.equal(statesModelInTla({ nodes: [], httpContract: { routes: [] } }), false);
});

test('State, Contract and Rules take the place of Model and Map for a model in TLA+', () => {
  assert.deepEqual(startReviewPage(toolShed).tabNames(), ['Findings', 'State', 'Contract', 'Rules', 'Entry points']);
});

test('a tab with nothing to draw is not offered', () => {
  assert.deepEqual(startReviewPage(lendingRules).tabNames(), ['Findings', 'State', 'Rules', 'Entry points']);
  assert.deepEqual(startReviewPage({ ...toolShed, nodes: toolShed.nodes.filter((node) => !isRule(node)) }).tabNames(), ['Findings', 'State', 'Contract', 'Entry points']);
});

test('any other graph has the tabs and the modes it had', () => {
  const page = startReviewPage(modelInToml);
  assert.deepEqual(page.tabNames(), ['Findings', 'Model', 'Entry points', 'Map']);
  page.openTab('Model'); assert.deepEqual(modesOf(page), ['By variable', 'Full', 'Rules']);
  assert.deepEqual(startReviewPage(withoutModel).tabNames(), ['Findings', 'Entry points', 'Map']);
});

test('only State has a switch, between one variable and all', () => {
  const page = startReviewPage(toolShed);
  page.openTab('State'); assert.deepEqual(modesOf(page), ['One variable', 'All']);
  ['Contract', 'Rules'].forEach((name) => { page.openTab(name); assert.deepEqual(modesOf(page), []); assert.equal(page.bar.hidden, true); });
});

test('State opens again on the drawing it was left on', () => {
  const page = startReviewPage(toolShed);
  page.openTab('State'); pressMode(page, 'All'); page.openTab('Rules'); page.openTab('State');
  assert.equal(page.full.hidden, false); assert.equal(page.variables.hidden, true);
});

test('each tab of the model draws in its place alone', () => {
  const page = startReviewPage(toolShed), placesShown = () => ['variables', 'full', 'contract', 'rules'].filter((place) => !page[place].hidden);
  page.openTab('State'); assert.deepEqual(placesShown(), ['variables']); assert.equal(page.modelPane.className, '');
  page.openTab('Contract'); assert.deepEqual(placesShown(), ['contract']);
  page.openTab('Rules'); assert.deepEqual(placesShown(), ['rules']);
  page.openTab('Entry points'); assert.equal(page.modelPane.className, 'off');
});

test('a link to the Model tab opens the state, and one to the map opens nothing where there is none', () => {
  const page = startReviewPage(toolShed);
  page.followLinkToTab('om'); assert.equal(page.shownTab(), 'Findings');
  page.followLinkToTab('md'); assert.equal(page.shownTab(), 'State');
});

test('the tabs of the model stand for each other', () => {
  const inTla = tabsOffered([ReviewTab.State, ReviewTab.Rules], true), inToml = tabsOffered([ReviewTab.Model], false);
  assert.equal(tabStandingFor(ReviewTab.Model, inTla, ReviewTab.Rules), ReviewTab.Rules);
  assert.equal(tabStandingFor(ReviewTab.Contract, inTla, ReviewTab.Findings), ReviewTab.State);
  assert.equal(tabStandingFor(ReviewTab.Rules, inToml, ReviewTab.Findings), ReviewTab.Model);
  assert.equal(tabStandingFor(ReviewTab.State, tabsOffered([], false), ReviewTab.Findings), null);
  assert.equal(tabStandingFor('no such tab', inTla, ReviewTab.Findings), null);
});

test('a wide screen, which has the findings beside the tabs, opens on the state, or on the map without a model', () => {
  const openedOn = (graph) => startReviewPage(graph, undefined, { isWide: true }).shownTab();
  assert.deepEqual([toolShed, modelInToml, withoutModel].map(openedOn), ['State', 'Model', 'Map']);
});

test('the tab shown stays from one graph to the next, or gives way to the one that stands for it', () => {
  const page = startReviewPage(toolShed);
  page.openTab('Contract');
  page.show({ ...toolShed, head: { ...toolShed.head, commit: 'another' } });
  assert.equal(page.shownTab(), 'Contract'); assert.equal(page.contract.hidden, false); assert.ok(page.contract.querySelector('.hc-route'));
  page.show(lendingRules); assert.equal(page.shownTab(), 'State'); assert.equal(page.contract.textContent, '');
  page.show(modelInToml); assert.equal(page.shownTab(), 'Model');
  page.show(withoutModel); assert.equal(page.shownTab(), 'Findings');
});

// ---- what led to the map ----

const FINDING_OF_CLASS = { kind: 'cycle', text: 'Two modules depend on each other.', class: 'cls:till', evidence: [] };
const waysOf = (page) => page.findings.all('button').map((button) => button.textContent);

test('a finding about a class leads to the map only where there is one', () => {
  assert.deepEqual(waysOf(startReviewPage({ ...withoutModel, findings: [FINDING_OF_CLASS] })), ['map']);
  const page = startReviewPage({ ...toolShed, findings: [FINDING_OF_CLASS] });
  assert.deepEqual(waysOf(page), []); assert.equal(page.findings.querySelector('.fd-main'), null);
});

const nextTurn = () => new Promise((resolve) => { setTimeout(resolve, 5); });
/** The graph with classes as if its model were written in TLA+. */
const classesWithModelInTla = { ...withoutModel, nodes: [...withoutModel.nodes, ...toolShed.nodes], links: [...withoutModel.links, ...toolShed.links], httpContract: toolShed.httpContract };

test('a stack leads to the map only where there is one', async () => {
  const waysToMap = async (graph) => {
    const page = startReviewPage(graph); await nextTurn();
    page.stacks.querySelector('.cs-ep').onclick(); assert.ok(page.stacks.querySelector('.cs-row'));
    return page.stacks.querySelectorAll('.cs-map').length;
  };
  assert.ok(await waysToMap(withoutModel) > 0); assert.equal(await waysToMap(classesWithModelInTla), 0);
});

test('an address with a tab opens it, and one of a stack on the map opens the entry points where there is no map', async () => {
  const openedBy = async (graph, addressParameters) => { const page = startReviewPage(graph, undefined, { addressParameters }); await nextTurn(); return page.shownTab(); };
  assert.equal(await openedBy(classesWithModelInTla, '?tab=md'), 'State'); assert.equal(await openedBy(classesWithModelInTla, '?tab=rules'), 'Rules');
  assert.equal(await openedBy(classesWithModelInTla, '?trace=1'), 'Entry points'); assert.equal(await openedBy(modelInToml, '?tab=md'), 'Model');
});

test('a finding about an element opens the tab that shows it', () => {
  const page = startReviewPage({ ...lendingRules, findings: [{ kind: 'invariantWithoutTest', text: 'No test.', element: 'invariant:Lending/TypeOk', evidence: [] }] });
  page.findings.all('button').find((button) => button.textContent === 'model').onclick();
  assert.equal(page.shownTab(), 'Rules'); assert.match(page.sheet.textContent, /^×TypeOkinvariant/);
});

test('the sheet names the code of an element, which leads to the map only where there is one', () => {
  const codeButtons = (page) => page.sheet.all('button').map((button) => button.textContent).filter((text) => text.includes('src/till.rs'));
  const inToml = startReviewPage(modelInToml), variable = modelInToml.nodes.find((node) => node.kind === 'variable' && node.name === 'amount');
  inToml.select(variable.id); assert.deepEqual(codeButtons(inToml), ['backend/src/till.rs::Till']);
  const inTla = startReviewPage({ ...modelInToml, httpContract: { routes: [] } });
  inTla.select(variable.id); assert.deepEqual(codeButtons(inTla), []); assert.match(inTla.sheet.textContent, /Codebackend\/src\/till\.rs::Till/);
});
