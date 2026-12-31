// The Rules tab: which rows it has, where they stand, and what the built page draws and says of
// them: node --test mockups/test/
// The graph fixtures/lending-rules.json is written by hand in the graph format, so that it has every kind of cover, a
// rule that nothing covers, references that lead nowhere, and a second model without a rule.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { RuleCoverKind, modelRulesRows } from '../model-rules-rows.js';
import { ruleColumns, placeModelRules } from '../model-rules-layout.js';
import { startReviewPage } from './review-page.mjs';

const PHONE_WIDTH = 352, COMPUTER_WIDTH = 932, WIDTHS = [PHONE_WIDTH, COMPUTER_WIDTH], BOX_HEIGHT = 44, TALL_BOX_HEIGHT = 78;
const lendingRules = JSON.parse(fs.readFileSync(new URL('fixtures/lending-rules.json', import.meta.url), 'utf8'));
const lendingModel = lendingRules.nodes.find((node) => node.id === 'model:Lending'), pageModel = lendingRules.nodes.find((node) => node.id === 'model:Page');
const rowsOfLending = () => modelRulesRows(lendingRules, lendingModel).rows;
const rowOf = (rows, ruleName) => rows.find((row) => row.rule.name === ruleName);
const namesWithoutCover = (rows) => rows.filter((row) => row.isNotCovered).map((row) => row.rule.name);
/** The graph with other values in the node of one rule. */
const withRuleChanged = (ruleName, changedFields) => ({ ...lendingRules, nodes: lendingRules.nodes.map((node) => (node.name === ruleName ? { ...node, ...changedFields } : node)) });

// ---- the rows ----

test('a row for each rule, the invariants before what must happen sooner or later', () => {
  assert.deepEqual(rowsOfLending().map((row) => row.rule.name), [
    'TypeOk', 'NoBookIsLentTwice', 'AtMostOneSyncRunRunning', 'NoLoanBeforeTheRule', 'LoansKeepTheirDueDay', 'OldLoansEnd', 'EverySyncRunEnds',
  ]);
});

const readNamesOf = (row) => row.readVariables.map((variable) => variable.name);

test('a rule has the variables it reads', () => {
  assert.deepEqual(readNamesOf(rowOf(rowsOfLending(), 'NoLoanBeforeTheRule')), ['lendingRule', 'loans']);
});

test('TLC, each test and each reference to the code cover an invariant', () => {
  assert.deepEqual(rowOf(rowsOfLending(), 'NoBookIsLentTwice').ruleCovers.map(({ kind, name, fileName }) => [kind, name, fileName]), [
    [RuleCoverKind.StateCheck, 'checked in every reached state', null],
    [RuleCoverKind.Test, 'of_two_loans_of_one_book_one_is_refused', 'loans.rs'],
    [RuleCoverKind.Test, 'a_book_taken_back_is_lent_again', 'loans.rs'],
    [RuleCoverKind.Code, 'loan_one_per_book', '0002_loan.sql'],
  ]);
});

test('the run that keeps a rule and its control run are one cover', () => {
  assert.deepEqual(rowOf(rowsOfLending(), 'OldLoansEnd').ruleCovers.map(({ kind, name, controlRunPaths }) => [kind, name, controlRunPaths]), [
    [RuleCoverKind.KeptByRun, 'EndOldLoansInSteps_old_loans_end.cfg', ['model/tla/runs/EndOldLoansInSteps_nobody_ends_them.cfg']],
    [RuleCoverKind.Test, 'an_old_loan_is_ended_the_next_day', []],
  ]);
});

test('two runs that keep a rule are one cover, which names both', () => {
  const { rows } = modelRulesRows(withRuleChanged('OldLoansEnd', { keptByRuns: ['runs/one.cfg', 'runs/other.cfg'], statedBy: [] }), lendingModel);
  assert.deepEqual(rowOf(rows, 'OldLoansEnd').ruleCovers.map(({ name, runPaths }) => [name, runPaths]), [['one.cfg, other.cfg', ['runs/one.cfg', 'runs/other.cfg']]]);
});

test('a test is named by all that follows its file, and a reference to a whole file by the file', () => {
  const statedBy = [{ reference: 'tests/desk/loans.rs::closing::one_is_refused', match: 'text' }, { reference: 'tests/desk/closing.rs', match: 'text' }];
  const { rows } = modelRulesRows(withRuleChanged('NoLoanBeforeTheRule', { statedBy }), lendingModel);
  assert.deepEqual(rowOf(rows, 'NoLoanBeforeTheRule').ruleCovers.map(({ name, fileName }) => [name, fileName]), [['closing::one_is_refused', 'loans.rs'], ['closing.rs', null]]);
});

test('neither a missing test nor a control run alone covers a rule', () => {
  assert.deepEqual(namesWithoutCover(rowsOfLending()), ['NoLoanBeforeTheRule', 'LoansKeepTheirDueDay', 'EverySyncRunEnds']);
  assert.deepEqual(rowOf(rowsOfLending(), 'EverySyncRunEnds').ruleCovers, []);
});

test('a check that TLC only works out does not cover an invariant', () => {
  const { rows } = modelRulesRows(withRuleChanged('TypeOk', { cover: 'computed' }), lendingModel);
  assert.ok(namesWithoutCover(rows).includes('TypeOk'));
});

test('a reference that leads nowhere says what is missing', () => {
  const rows = rowsOfLending(), missingTexts = (ruleName) => rowOf(rows, ruleName).ruleCovers.map((ruleCover) => ruleCover.missingText);
  assert.deepEqual(missingTexts('AtMostOneSyncRunRunning'), [null, null, 'not in this file']);
  assert.deepEqual(missingTexts('LoansKeepTheirDueDay'), ['no such file']);
});

test('a rule that the branch removes is not said to lack a cover', () => {
  const { rows } = modelRulesRows(withRuleChanged('NoLoanBeforeTheRule', { status: 'removed' }), lendingModel);
  assert.equal(rowOf(rows, 'NoLoanBeforeTheRule').isNotCovered, false);
});

test('a variable that a rule no longer reads is not drawn for it', () => {
  const links = lendingRules.links.map((link) => (link.from.endsWith('/NoLoanBeforeTheRule') && link.to.endsWith('/loans') ? { ...link, status: 'removed' } : link));
  assert.deepEqual(readNamesOf(rowOf(modelRulesRows({ ...lendingRules, links }, lendingModel).rows, 'NoLoanBeforeTheRule')), ['lendingRule']);
});

test('a rule that two models share is one of each', () => {
  const graph = withRuleChanged('TypeOk', { models: ['model:Lending', 'model:Page'] });
  assert.deepEqual([lendingModel, pageModel].map((model) => modelRulesRows(graph, model).rows.filter((row) => row.rule.name === 'TypeOk').length), [1, 1]);
});

test('a model without a rule has nothing to draw', () => { assert.equal(modelRulesRows(lendingRules, pageModel), null); });

// ---- where they stand ----

function draw(graph, width) {
  const modelRules = modelRulesRows(graph, lendingModel), columns = ruleColumns(width), heights = (list) => new Map(list.map(({ id }) => [id, BOX_HEIGHT]));
  // One box in three beside the rules takes more lines than the others.
  const coverHeights = new Map(modelRules.rows.flatMap((row) => row.ruleCovers).map(({ id }, index) => [id, index % 3 ? BOX_HEIGHT : TALL_BOX_HEIGHT]));
  return { modelRules, columns, placed: placeModelRules(modelRules, columns, { rules: heights(modelRules.rows), covers: coverHeights }) };
}
const everyDrawing = () => WIDTHS.map((width) => ({ width, ...draw(lendingRules, width) }));
const middleOf = (box) => box.y + box.height / 2;
const boxesOf = (placed) => [placed.ruleBoxes, placed.coverBoxes].flatMap((boxes) => [...boxes.values()]);
const meet = (one, other) => one.x < other.x + other.width && other.x < one.x + one.width && one.y < other.y + other.height && other.y < one.y + one.height;
const goesThrough = ([[x1, y1], [x2, y2]], box) => Math.min(x1, x2) < box.x + box.width && Math.max(x1, x2) > box.x && Math.min(y1, y2) < box.y + box.height && Math.max(y1, y2) > box.y;

test('everything stands inside the drawing, and no two boxes on each other', () => {
  everyDrawing().forEach(({ columns, placed }) => {
    const boxes = boxesOf(placed);
    boxes.forEach((box, index) => {
      assert.ok(box.x >= 0 && box.x + box.width <= columns.drawingWidth && box.y >= 0 && box.y + box.height <= placed.height);
      boxes.slice(index + 1).forEach((other) => assert.ok(!meet(box, other)));
    });
  });
});

test('the two columns, rules at the left, fit a computer and a phone without moving sideways', () => {
  everyDrawing().forEach(({ width, columns }) => { assert.equal(columns.rules.x, 0); assert.ok(columns.drawingWidth <= width); });
});

test('the drawing is wider than the frame only where both columns at their smallest do not fit', () => {
  const narrowestFrame = 254;
  assert.equal(ruleColumns(narrowestFrame).drawingWidth, narrowestFrame);
  assert.equal(ruleColumns(narrowestFrame - 40).drawingWidth, narrowestFrame);
});

test('no line goes through a box', () => {
  everyDrawing().forEach(({ placed }) => {
    placed.ruleLines.flatMap((line) => line.stretches).forEach((stretch) => boxesOf(placed).forEach((box) => assert.ok(!goesThrough(stretch, box))));
  });
});

test('a rule has a line to everything beside it, and none where there is nothing', () => {
  everyDrawing().forEach(({ modelRules, placed }) => {
    modelRules.rows.forEach((row) => {
      const line = placed.ruleLines.find((candidate) => candidate.ruleId === row.id);
      if (!row.ruleCovers.length) { assert.equal(line, undefined); return; }
      const ends = line.stretches.slice(-row.ruleCovers.length).map(([, end]) => end);
      assert.deepEqual(ends, row.ruleCovers.map(({ id }) => [placed.coverBoxes.get(id).x, middleOf(placed.coverBoxes.get(id))]));
    });
  });
});

// ---- the page ----

const press = (parent, text) => parent.all('button').find((button) => button.textContent === text).onclick();
function openRules(graph) { const tab = startReviewPage(graph, { width: PHONE_WIDTH, height: BOX_HEIGHT }); tab.openTab('Rules'); return tab; }
const boxesInDrawing = (tab) => tab.rules.querySelectorAll('[data-element]');
const boxOf = (tab, id) => boxesInDrawing(tab).find((box) => box.dataset.element === id);
const coverBoxOf = (tab, words) => tab.rules.querySelectorAll('.ru-cover').find((box) => box.textContent.includes(words));
function pickModel(tab, modelId) { const picker = tab.bar.all('select')[0]; picker.value = modelId; picker.onchange(); }

test('the list of models stays, and a model without a rule picked there opens on its state, without the tab', () => {
  const tab = openRules(lendingRules);
  pickModel(tab, 'model:Page');
  assert.equal(tab.shownTab(), 'State'); assert.ok(!tab.tabNames().includes('Rules')); assert.equal(tab.rules.hidden, true); assert.equal(tab.rules.textContent, '');
  pickModel(tab, 'model:Lending');
  assert.ok(tab.tabNames().includes('Rules'));
});

test('the count says how many rules nothing covers, and only where a phone does not show them all', () => {
  assert.equal(openRules(lendingRules).rules.querySelector('.ru-count').textContent, '7 rules, 3 not covered');
  const withFewRules = { ...lendingRules, nodes: lendingRules.nodes.filter((node) => node.kind !== 'eventually') };
  assert.equal(openRules(withFewRules).rules.querySelector('.ru-count'), null);
});

test('a rule that nothing covers says so, and no other does', () => {
  const marked = openRules(lendingRules).rules.querySelectorAll('.ru-not-covered');
  assert.deepEqual(marked.map((box) => box.querySelector('.vp-heading').textContent), ['NoLoanBeforeTheRuleinvariantnot covered', 'LoansKeepTheirDueDayinvariantnot covered', 'EverySyncRunEndssooner or laternot covered']);
});

test('the box of a rule names the variables it reads under its name, and no variable has a box', () => {
  const tab = openRules(lendingRules), box = boxOf(tab, 'invariant:Lending/NoLoanBeforeTheRule');
  assert.deepEqual(box.querySelectorAll('.ru-read').map((name) => name.textContent), ['lendingRule', 'loans']);
  assert.equal(tab.rules.querySelectorAll('.vp-variable').length, 0);
});

test('a test or code is written by its name first, then its file', () => {
  const box = coverBoxOf(openRules(lendingRules), 'of_two_starts');
  assert.deepEqual(box.children.map((part) => [part.className, part.textContent]), [['ru-cover-label', 'test'], ['ru-cover-name', 'of_two_starts_one_is_refused'], ['ru-cover-file', 'sync_run.rs']]);
});

test('a missing reference looks different from a cover', () => {
  const { rules } = openRules(lendingRules);
  assert.deepEqual(rules.querySelectorAll('.ru-missing').map((box) => box.textContent), ['code · not in this filesync_run_one_running0005_sync_run.sql', 'test · no such filea_new_rule_leaves_the_due_dayslending_rule.rs']);
});

test('the control run is a line in the box of the run that keeps the rule, and has no box of its own', () => {
  const { rules } = openRules(lendingRules);
  assert.deepEqual(rules.querySelectorAll('.ru-cover').map((box) => box.textContent).filter((words) => /\.cfg/.test(words)), ['TLC · kept by the runEndOldLoansInSteps_old_loans_end.cfgcontrol run breaks it, as expected']);
  assert.equal(rules.querySelectorAll('.ru-control-run').length, 1);
});

test('a missing reference is red, a rule that nothing covers orange', () => {
  const page = fs.readFileSync(new URL('../review-app.html', import.meta.url), 'utf8');
  assert.match(page, /\.mv \.ru-cover\.ru-missing \{ border-color: var\(--missing-cover\); color: var\(--missing-cover\); \}/);
  assert.match(page, /\.mv \.ru-box\.ru-not-covered \{ border-color: var\(--removed\); \}/);
});

test('a rule opens its sheet, and a second tap closes it', () => {
  const tab = openRules(lendingRules), box = boxOf(tab, 'invariant:Lending/NoBookIsLentTwice');
  box.onclick(); assert.match(tab.sheet.textContent, /NoBookIsLentTwiceinvariant · checked.*A book is out at most once\./); assert.ok(box.classNames.includes('selected'));
  box.onclick(); assert.equal(tab.sheet.hidden, true); assert.ok(!box.classNames.includes('selected'));
});

test('the name of a variable opens its sheet, not that of its rule, and the rules that read it stand out', () => {
  const tab = openRules(lendingRules), standingOut = () => tab.rules.querySelectorAll('.ru-reads-selected').map((box) => box.dataset.element);
  assert.deepEqual(standingOut(), []);
  let isStopped = false;
  boxOf(tab, 'variable:Lending/lendingRule').onclick({ stopPropagation: () => { isStopped = true; } });
  assert.ok(isStopped); assert.match(tab.sheet.textContent, /lendingRulevariable/);
  assert.deepEqual(standingOut(), ['invariant:Lending/TypeOk', 'invariant:Lending/NoLoanBeforeTheRule']);
});

test('a finding about a rule opens the rules of its model with the rule selected', () => {
  const tab = startReviewPage(lendingRules, { width: PHONE_WIDTH, height: BOX_HEIGHT });
  tab.select('invariant:Lending/NoLoanBeforeTheRule');
  assert.equal(tab.shownTab(), 'Rules');
  assert.ok(boxOf(tab, 'invariant:Lending/NoLoanBeforeTheRule').classNames.includes('selected'));
});

test('what covers a rule gives its full reference, and leads to the rule', () => {
  const tab = openRules(lendingRules);
  coverBoxOf(tab, 'of_two_starts').onclick();
  assert.match(tab.sheet.textContent, /testbackend\/tests\/sync_run\.rs::of_two_starts_one_is_refusedCoversAtMostOneSyncRunRunning$/);
  press(tab.sheet, 'AtMostOneSyncRunRunning');
  assert.ok(boxOf(tab, 'invariant:Lending/AtMostOneSyncRunRunning').classNames.includes('selected'));
});

test('a missing reference says so in its sheet, and a run names its control run', () => {
  const tab = openRules(lendingRules);
  coverBoxOf(tab, 'sync_run_one_running').onclick(); assert.match(tab.sheet.textContent, /backend\/migrations\/0005_sync_run\.sql::sync_run_one_running not in this file/);
  coverBoxOf(tab, 'old_loans_end').onclick();
  assert.match(tab.sheet.textContent, /kept by the runmodel\/tla\/runs\/EndOldLoansInSteps_old_loans_end\.cfgControl run.*as expected.*model\/tla\/runs\/EndOldLoansInSteps_nobody_ends_them\.cfgCoversOldLoansEnd$/);
});

test('a rule with a control run only says in its sheet that no run keeps it', () => {
  const tab = openRules(lendingRules);
  boxOf(tab, 'eventually:Lending/EverySyncRunEnds').onclick();
  assert.match(tab.sheet.textContent, /No run keeps this\.Control run.*SyncInSteps_nothing_fails_it\.cfg/);
});

test('the check of every state gives the place of the rule', () => {
  const tab = openRules(lendingRules);
  coverBoxOf(tab, 'checked in every reached state').onclick();
  assert.match(tab.sheet.textContent, /TLC tries to break it in every state it reachesCoversTypeOkTLA\+model\/tla\/Lending\.tla:40$/);
});
