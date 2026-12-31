// The Rules mode of the Model tab: which rows it has, where they stand, and what the built page draws and says of
// them: node --test mockups/test/
// The graph fixtures/lending-rules.json is written by hand in the graph format, so that it has every kind of cover, a
// rule that nothing covers, references that lead nowhere, and a second model without a rule.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { RuleCoverKind, modelRulesRows } from '../model-rules-rows.js';
import { ruleColumns, placeModelRules } from '../model-rules-layout.js';
import { startModelTab } from './model-tab.mjs';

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

test('a rule has the variables it reads, and a variable that no rule reads is left out', () => {
  const { variables, rows } = modelRulesRows(lendingRules, lendingModel);
  assert.deepEqual(variables.map((variable) => variable.name), ['lendingRule', 'loans', 'syncRuns']);
  assert.deepEqual(rowOf(rows, 'NoLoanBeforeTheRule').variableIds, ['variable:Lending/lendingRule', 'variable:Lending/loans']);
});

test('TLC, each test and each reference to the code cover an invariant', () => {
  assert.deepEqual(rowOf(rowsOfLending(), 'NoBookIsLentTwice').ruleCovers.map(({ kind, name }) => [kind, name]), [
    [RuleCoverKind.StateCheck, 'checked in every reached state'],
    [RuleCoverKind.Test, 'loans.rs::of_two_loans_of_one_book_one_is_refused'],
    [RuleCoverKind.Test, 'loans.rs::a_book_taken_back_is_lent_again'],
    [RuleCoverKind.Code, '0002_loan.sql::loan_one_per_book'],
  ]);
});

test('what must happen sooner or later has the runs that keep it and those that break it', () => {
  assert.deepEqual(rowOf(rowsOfLending(), 'OldLoansEnd').ruleCovers.map(({ kind, name }) => [kind, name]), [
    [RuleCoverKind.KeptByRun, 'EndOldLoansInSteps_old_loans_end.cfg'],
    [RuleCoverKind.BrokenByRun, 'EndOldLoansInSteps_nobody_ends_them.cfg'],
    [RuleCoverKind.Test, 'old_loans.rs::an_old_loan_is_ended_the_next_day'],
  ]);
});

test('neither a missing test nor a run that breaks the rule covers it', () => {
  assert.deepEqual(namesWithoutCover(rowsOfLending()), ['NoLoanBeforeTheRule', 'LoansKeepTheirDueDay', 'EverySyncRunEnds']);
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
  assert.deepEqual(rowOf(modelRulesRows({ ...lendingRules, links }, lendingModel).rows, 'NoLoanBeforeTheRule').variableIds, ['variable:Lending/lendingRule']);
});

test('a rule that two models share is one of each', () => {
  const graph = withRuleChanged('TypeOk', { models: ['model:Lending', 'model:Page'] });
  assert.deepEqual([lendingModel, pageModel].map((model) => modelRulesRows(graph, model).rows.filter((row) => row.rule.name === 'TypeOk').length), [1, 1]);
});

test('a model without a rule has nothing to draw', () => { assert.equal(modelRulesRows(lendingRules, pageModel), null); });

// ---- where they stand ----

function draw(graph, width) {
  const modelRules = modelRulesRows(graph, lendingModel), columns = ruleColumns(width, modelRules.variables.length), heights = (list) => new Map(list.map(({ id }) => [id, BOX_HEIGHT]));
  // One box in three beside the rules takes more lines than the others.
  const coverHeights = new Map(modelRules.rows.flatMap((row) => row.ruleCovers).map(({ id }, index) => [id, index % 3 ? BOX_HEIGHT : TALL_BOX_HEIGHT]));
  return { modelRules, columns, placed: placeModelRules(modelRules, columns, { variables: heights(modelRules.variables), rules: heights(modelRules.rows), covers: coverHeights }) };
}
/** A model with more variables than lines side by side have room for on one rule. */
function graphWithManyVariables() {
  const variables = Array.from({ length: 6 }, (_, index) => ({ kind: 'variable', id: 'variable:Lending/kept' + index, name: 'kept' + index, status: 'unchanged', models: ['model:Lending'] }));
  const links = variables.map(({ id }) => ({ from: 'invariant:Lending/TypeOk', to: id, kind: 'reads', status: 'unchanged' }));
  return { ...lendingRules, nodes: [...lendingRules.nodes, ...variables], links: [...lendingRules.links, ...links] };
}
const everyDrawing = () => [lendingRules, graphWithManyVariables()].flatMap((graph) => WIDTHS.map((width) => ({ width, ...draw(graph, width) })));
const middleOf = (box) => box.y + box.height / 2;
const boxesOf = (placed) => [placed.variableBoxes, placed.ruleBoxes, placed.coverBoxes].flatMap((boxes) => [...boxes.values()]);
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

test('the drawing fits a computer, and on a phone the rules are in sight before it is moved', () => {
  assert.ok(draw(lendingRules, COMPUTER_WIDTH).columns.drawingWidth <= COMPUTER_WIDTH);
  const { rules } = draw(lendingRules, PHONE_WIDTH).columns;
  assert.ok(rules.x + rules.width <= PHONE_WIDTH);
});

test('no line goes through a box', () => {
  everyDrawing().forEach(({ placed }) => {
    [...placed.variableLines, ...placed.ruleLines].flatMap((line) => line.stretches).forEach((stretch) => boxesOf(placed).forEach((box) => assert.ok(!goesThrough(stretch, box))));
  });
});

test('a variable has a line to each rule that reads it, which reaches the box of the rule', () => {
  everyDrawing().forEach(({ modelRules, placed }) => {
    modelRules.variables.forEach(({ id }) => {
      const readingRows = modelRules.rows.filter((row) => row.variableIds.includes(id)), line = placed.variableLines.find((candidate) => candidate.variableId === id);
      line.stretches.slice(-readingRows.length).forEach(([, [x, y]], index) => {
        const ruleBox = placed.ruleBoxes.get(readingRows[index].id);
        assert.equal(x, ruleBox.x); assert.ok(y > ruleBox.y && y < ruleBox.y + ruleBox.height);
      });
    });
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

test('rules that read no variable start at the left', () => { assert.equal(ruleColumns(PHONE_WIDTH, 0).rules.x, 0); });

// ---- the page ----

const press = (parent, text) => parent.all('button').find((button) => button.textContent === text).onclick();
const modesOf = (tab) => tab.bar.all('button').map((button) => button.textContent);
function openRules(graph) { const tab = startModelTab(graph, { width: PHONE_WIDTH, height: BOX_HEIGHT }); press(tab.bar, 'Rules'); return tab; }
const boxesInDrawing = (tab) => tab.rules.querySelectorAll('[data-element]');
const boxOf = (tab, id) => boxesInDrawing(tab).find((box) => box.dataset.element === id);
const coverBoxOf = (tab, words) => tab.rules.querySelectorAll('.ru-cover').find((box) => box.textContent.includes(words));
function pickModel(tab, modelId) { const picker = tab.bar.all('select')[0]; picker.value = modelId; picker.onchange(); }

test('the mode is not offered where the model has no rule', () => {
  const withoutRules = { ...lendingRules, nodes: lendingRules.nodes.filter((node) => node.kind !== 'invariant' && node.kind !== 'eventually') };
  assert.deepEqual(modesOf(startModelTab(lendingRules)), ['By variable', 'Full', 'Rules']); assert.deepEqual(modesOf(startModelTab(withoutRules)), ['By variable', 'Full']);
});

test('the list of models stays, and a model without a rule picked there opens by variable', () => {
  const tab = openRules(lendingRules);
  pickModel(tab, 'model:Page');
  assert.deepEqual(modesOf(tab), ['By variable', 'Full']); assert.equal(tab.rules.hidden, true); assert.equal(tab.rules.textContent, '');
});

test('the count says how many rules nothing covers, and only where a phone does not show them all', () => {
  assert.equal(openRules(lendingRules).rules.querySelector('.ru-count').textContent, '7 rules, 3 not covered');
  const withFewRules = { ...lendingRules, nodes: lendingRules.nodes.filter((node) => node.kind !== 'eventually') };
  assert.equal(openRules(withFewRules).rules.querySelector('.ru-count'), null);
});

test('a rule that nothing covers says so, and no other does', () => {
  const marked = openRules(lendingRules).rules.querySelectorAll('.ru-not-covered');
  assert.deepEqual(marked.map((box) => box.textContent), ['NoLoanBeforeTheRuleinvariantnot covered', 'LoansKeepTheirDueDayinvariantnot covered', 'EverySyncRunEndssooner or laternot covered']);
});

test('a missing reference and a run that breaks the rule look different from a cover', () => {
  const { rules } = openRules(lendingRules);
  assert.deepEqual(rules.querySelectorAll('.ru-missing').map((box) => box.textContent), ['code · not in this file0005_sync_run.sql::sync_run_one_running', 'test · no such filelending_rule.rs::a_new_rule_leaves_the_due_days']);
  assert.deepEqual(rules.querySelectorAll('.ru-can-be-broken').map((box) => box.textContent), ['TLC · can be brokenEndOldLoansInSteps_nobody_ends_them.cfg', 'TLC · can be brokenSyncInSteps_nothing_fails_it.cfg']);
});

test('a rule opens its sheet, and a second tap closes it', () => {
  const tab = openRules(lendingRules), box = boxOf(tab, 'invariant:Lending/NoBookIsLentTwice');
  box.onclick(); assert.match(tab.sheet.textContent, /NoBookIsLentTwiceinvariant · checked.*A book is out at most once\./); assert.ok(box.classNames.includes('selected'));
  box.onclick(); assert.equal(tab.sheet.hidden, true); assert.ok(!box.classNames.includes('selected'));
});

test('only the lines of the variable selected stand out', () => {
  const tab = openRules(lendingRules), selectedLines = () => tab.rules.all('path').filter((line) => line.classNames.includes('selected'));
  assert.equal(selectedLines().length, 0);
  boxOf(tab, 'variable:Lending/loans').onclick();
  assert.equal(selectedLines().length, 1);
});

test('what covers a rule gives its full reference, and leads to the rule', () => {
  const tab = openRules(lendingRules);
  coverBoxOf(tab, 'of_two_starts').onclick();
  assert.match(tab.sheet.textContent, /testbackend\/tests\/sync_run\.rs::of_two_starts_one_is_refusedCoversAtMostOneSyncRunRunning$/);
  press(tab.sheet, 'AtMostOneSyncRunRunning');
  assert.ok(boxOf(tab, 'invariant:Lending/AtMostOneSyncRunRunning').classNames.includes('selected'));
});

test('a missing reference says so in its sheet, a run whether it can break the rule', () => {
  const tab = openRules(lendingRules);
  coverBoxOf(tab, 'sync_run_one_running').onclick(); assert.match(tab.sheet.textContent, /backend\/migrations\/0005_sync_run\.sql::sync_run_one_running not in this file/);
  coverBoxOf(tab, 'nobody_ends_them').onclick(); assert.match(tab.sheet.textContent, /model\/tla\/runs\/EndOldLoansInSteps_nobody_ends_them\.cfgCan breakOldLoansEnd$/);
});

test('the check of every state gives the place of the rule', () => {
  const tab = openRules(lendingRules);
  coverBoxOf(tab, 'checked in every reached state').onclick();
  assert.match(tab.sheet.textContent, /TLC tries to break it in every state it reachesCoversTypeOkTLA\+model\/tla\/Lending\.tla:40$/);
});
