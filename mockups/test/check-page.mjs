// Drives the review page served by `shape serve` in headless Chrome and checks what a reader would
// see, at a computer's width and at a phone's (390×844, a touch phone):
//   node mockups/test/check-page.mjs [http://localhost:8777] [repo] [--shots <folder>] [--time]
// It needs a service without sign-in that holds the repository, synced, and Chrome; it is not part
// of node --test. It adds a platform `check-lab` (gitlab, no tool) to set a made-up token on, and
// removes it at the end. --shots writes PNG pictures of the repositories, a branch's map and the
// settings at both widths; --time measures how long the map takes to be drawn, the first time
// (nothing kept) and the second (the layout kept in the browser), at a computer's settings and on
// a phone with the processor slowed four times. The page saved as one file ("Whole page · HTML")
// is then opened from disk, where it must draw its map without asking for anything.
import { spawn } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import { pathToFileURL } from 'node:url';
import { placeGraph } from '../placed-layout.mjs'; import { LinkKind, matchesAmong, matchesOfField } from '../links-between-parts.js'; import { ReviewTab, statesModelInTla } from '../review-tab.js';
const args = process.argv.slice(2), flag = (name) => { const i = args.indexOf(name); if (i < 0) return null; const v = args[i + 1]; args.splice(i, v && !v.startsWith('--') ? 2 : 1); return v || true; };
const shots = flag('--shots'), timing = flag('--time');
const base = (args[0] || 'http://localhost:8777').replace(/\/$/, ''), repo = args[1] || 'code-review';
const chromes = ['C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', '/usr/bin/google-chrome', '/usr/bin/chromium'];
const chrome = process.env.CHROME || chromes.find((c) => fs.existsSync(c));
if (!chrome) { console.error('Chrome not found: set CHROME'); process.exit(2); }
const COVER_SENTENCES = { checked: 'TLC tries to break it in every state it reaches', computed: 'TLC works it out, nothing judges the result', tested: 'a Rust test checks it against the code', declared: 'only written down' };
const MARKER = 'made-up-check-page-marker-7f3c', PLATFORM = 'check-lab', origin = new URL(base).origin;
const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'shape-check-')), port = 9300 + Math.floor(Math.random() * 500);
const proc = spawn(chrome, ['--headless=new', '--disable-gpu', '--no-first-run', '--remote-debugging-port=' + port, '--user-data-dir=' + profile, 'about:blank'], { stdio: 'ignore' });
// A hard time limit: Chrome goes whatever happens.
const limit = setTimeout(() => { console.error('FAILED: time limit reached'); proc.kill(); process.exit(3); }, (timing ? 600 : 300) * 1000);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0, saved = null;
function check(ok, what) { console.log((ok ? 'ok    ' : 'FAILED ') + what); if (!ok) failed++; }
// The service's endpoints, called from here as the page calls them.
const api = (method, route, body) => fetch(base + '/api/' + route, { method, headers: { origin, 'content-type': 'application/json' }, body: body ? JSON.stringify(body) : undefined }).then((r) => r.json());
const classes = (g) => g.nodes.filter((n) => n.kind === 'class').length;
try {
  // The graph with the most classes: the branch whose map is opened, drawn and timed.
  const ix = await api('GET', 'repos/' + repo + '/branches');
  const graphs = [{ id: 'project', hash: 'project', route: 'project/graph' }].filter(() => ix.project).concat(ix.mrs.map((m) => ({ id: m.id, hash: 'mr=' + encodeURIComponent(m.id), route: 'branches/' + encodeURIComponent(m.id) + '/graph' })));
  for (const g of graphs) g.classes = classes(await (await fetch(base + '/api/repos/' + repo + '/' + g.route, { headers: { origin } })).json());
  const largest = graphs.reduce((a, b) => (b.classes > a.classes ? b : a));
  const branch = graphs.filter((g) => g.id !== 'project').reduce((a, b) => (!a || b.classes > a.classes ? b : a), null);
  console.log('graphs: ' + graphs.map((g) => g.id + ' ' + g.classes).join(', ') + '; largest ' + largest.id);
  await api('DELETE', 'platforms/' + PLATFORM);
  check((await api('POST', 'platforms', { name: PLATFORM, kind: 'gitlab', host: 'gitlab.example.com', cli: false })).ok, 'a platform to set a token on is added');

  let target;
  for (let i = 0; i < 50 && !target; i++) { await sleep(200); try { target = (await (await fetch('http://127.0.0.1:' + port + '/json')).json()).find((t) => t.type === 'page'); } catch { /* not up yet */ } }
  const ws = new WebSocket(target.webSocketDebuggerUrl), waits = new Map(), errors = [], asked = [];
  let id = 0;
  await new Promise((r) => { ws.onopen = r; });
  ws.onmessage = (m) => {
    const v = JSON.parse(m.data);
    if (v.id && waits.has(v.id)) { waits.get(v.id)(v); waits.delete(v.id); }
    if (v.method === 'Runtime.exceptionThrown') errors.push(v.params.exceptionDetails.exception?.description || v.params.exceptionDetails.text);
    if (v.method === 'Runtime.consoleAPICalled' && v.params.type === 'error') errors.push(v.params.args.map((a) => a.value).join(' '));
    if (v.method === 'Network.requestWillBeSent') asked.push(v.params.request.url);
  };
  const send = (method, params = {}) => new Promise((r) => { waits.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  const run = async (expression) => { const v = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (v.result.exceptionDetails) throw new Error(v.result.exceptionDetails.exception?.description || 'evaluate failed'); return v.result.result.value; };
  const until = async (expression, what, tries = 150) => { for (let i = 0; i < tries; i++) { if (await run(expression)) return true; await sleep(150); } check(false, 'waited for ' + what); return false; };
  const go = async (hash) => { await run('location.hash = ' + JSON.stringify(hash)); await sleep(300); };
  const shot = async (name) => {
    if (!shots) return;
    fs.mkdirSync(shots, { recursive: true });
    const png = await send('Page.captureScreenshot', { format: 'png' });
    fs.writeFileSync(path.join(shots, name + '.png'), Buffer.from(png.result.data, 'base64'));
  };
  const SIZES = [['computer', 1360, 860], ['phone', 390, 844]];
  const device = async (name, width, height) => {
    const phone = name === 'phone';
    await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: phone ? 2 : 1, mobile: phone });
    await send('Emulation.setTouchEmulationEnabled', { enabled: phone, maxTouchPoints: phone ? 5 : 1 });
    await send('Emulation.setUserAgentOverride', { userAgent: phone ? 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36' : '' });
  };
  const boxes = 'document.querySelectorAll("#pm-world .pm-c0, #pm-world .pm-s").length';
  await send('Runtime.enable'); await send('Page.enable'); await send('Network.enable');

  for (const [name, width, height] of SIZES) {
    console.log('--- ' + name + ' (' + width + '×' + height + ')');
    await device(name, width, height);
    await send('Page.navigate', { url: base + '/#repos' });
    await until('!!document.querySelector(".rp-row")', 'the repositories');
    check(await run('[].some.call(document.querySelectorAll(".rp-row .rp-name"), function (e) { return e.textContent === ' + JSON.stringify(repo) + '; })'), 'the home lists the repository ' + repo);
    const barTop = await run('document.getElementById("ap-bar").getBoundingClientRect().top');
    check(name === 'phone' ? barTop > height / 2 : barTop === 0, 'the bar is ' + (name === 'phone' ? 'along the bottom' : 'across the top'));
    check(await run('document.documentElement.scrollWidth <= window.innerWidth'), 'nothing is wider than the screen');
    await shot('repositories-' + name);

    await go('repo=' + repo);
    await until('!!document.querySelector(".mr-where")', 'the repository page');
    check(await run('!!document.querySelector(".pj-card")') === !!ix.project, 'the repository page leads to the project on its target branch');
    const names = await run('[].map.call(document.querySelectorAll(".mr-row .mr-name"), function (e) { return e.textContent; })');
    check(ix.mrs.length > 0 && ix.mrs.every((m) => names.some((t) => t.indexOf(m.branch) === 0)), 'every branch not yet merged is listed by its name (' + ix.mrs.length + ')');
    check(await run('document.documentElement.scrollWidth <= window.innerWidth'), 'nothing is wider than the screen');

    if (ix.project) {
      await go('repo=' + repo + '&project');
      if (await until('!!(window.RV.exporting.current() && document.querySelector(".ov-stats"))', 'the project view')) {
        check(await run('!window.RV.exporting.current().g.base'), 'the project view compares nothing');
        const first = await run('document.querySelector(".ov-stats b").textContent');
        check(+first > 0, 'the overview has numbers (' + first + ' modules)');
        await until('!!window.RV.mapSvg()', 'the project\'s map to be laid out', 400);
        const map = await run('(function () { var m = window.RV.mapSvg(); return m && { ok: new DOMParser().parseFromString(m.text, "image/svg+xml").getElementsByTagName("parsererror").length === 0, rects: (m.text.match(/<rect/g) || []).length }; })()');
        check(map && map.ok && map.rects > 10, 'the map exports as well-formed SVG (' + (map ? map.rects + ' boxes' : 'none') + ')');
        const mm = await run('window.RV.exporting.mermaid(window.RV.exporting.current().g)');
        check(/^flowchart LR\n  m0\["/.test(mm), 'the Mermaid text has modules');
        const page = await run('fetch(location.pathname).then(function (r) { return r.text(); }).then(function (app) { var t = window.RV.exporting.page(app, window.RV.exporting.current()); return { t: t, n: t.length, graph: t.indexOf("id=\\"rv-graph\\"") > 0, layout: t.indexOf("id=\\"rv-layout\\"") > 0 }; })');
        saved = saved || page.t;
        check(page.graph && page.layout, 'the page saved as one file holds the graph and the map laid out here (' + Math.round(page.n / 1024) + ' KB)');
        await run('document.querySelector(".mr-exp").click()'); await sleep(200);
        const items = await run('[].map.call(document.querySelectorAll(".mr-ex button"), function (b) { return b.firstChild.textContent + (b.disabled ? " (off)" : ""); })');
        check(items.length === 6 && !items.some((t) => / \(off\)$/.test(t)), 'the export menu offers ' + items.length + ' formats');
        await run('document.querySelector(".mr-exp").click()');
      }
    }

    // The state of the model, only there when the project states one, in the tab of its own that a model in TLA+ has
    // or in the Model tab. The variables, each opened into its parts, then all of them in one picture.
    if (ix.project) {
      const graph = await (await fetch(base + '/api/repos/' + repo + '/project/graph', { headers: { origin } })).json();
      const models = graph.nodes.filter((n) => n.kind === 'model'), nodesById = Object.fromEntries(graph.nodes.map((n) => [n.id, n])), matches = graph.matches || [];
      const variablesOf = (model) => graph.nodes.filter((n) => n.kind === 'variable' && n.models[0] === model.id);
      const partIdsUnder = (variables) => {
        const reached = new Set(), waiting = variables.flatMap((variable) => (variable.heldParts || []).map((held) => held.part));
        while (waiting.length) { const partId = waiting.pop(); if (!reached.has(partId)) { reached.add(partId); nodesById[partId].fields.forEach((f) => (f.heldParts || []).forEach((held) => waiting.push(held.part))); } }
        return reached;
      };
      const isInTla = statesModelInTla(graph), stateTab = isInTla ? ReviewTab.State : ReviewTab.Model;
      const isTabOffered = (tab) => run('getComputedStyle(document.querySelector(".rv-tabs [data-tab=' + tab + ']")).display !== "none"');
      check(await isTabOffered(stateTab) === models.length > 0, 'the tab of the state is ' + (models.length ? 'there' : 'not there, for want of a model'));
      check(await isTabOffered(ReviewTab.Map) === !isInTla, 'the Map tab is ' + (isInTla ? 'not there, since the model is in TLA+' : 'there'));
      check(await run('[].every.call(document.querySelectorAll(".rv-tabs button"), function (e) { return e.scrollWidth <= e.clientWidth + 1; }) && document.querySelector(".rv-tabs").scrollWidth <= window.innerWidth'), 'the names of the tabs fit the bar');
      if (models.length) {
        await run('window.RV.tab(' + JSON.stringify(stateTab) + ')');
        const largest = models.reduce((one, other) => (partIdsUnder(variablesOf(other)).size > partIdsUnder(variablesOf(one)).size ? other : one)), variables = variablesOf(largest);
        check(await run('!!document.querySelector("#mv-bar select")') === models.length > 1, models.length > 1 ? 'a model can be chosen among ' + models.length : 'there is nothing to choose with one model');
        if (models.length > 1) check(await run('document.querySelector("#mv-bar select").value') === largest.id, 'it opens on the model with the most parts, ' + largest.name);
        const listed = await run('[].map.call(document.querySelectorAll("#rv-md .mv-variable"), function (e) { return e.dataset.element; })');
        check(listed.join() === variables.map((v) => v.id).join(), 'it opens on the variables alone (' + listed.length + ' of ' + variables.length + ')');
        check(await run('[].every.call(document.querySelectorAll("#rv-md .mv-variable"), function (e) { return e.scrollHeight <= e.clientHeight + 1 && e.scrollWidth <= e.clientWidth + 1; }) && document.documentElement.scrollWidth <= window.innerWidth'), 'every name fits its box and nothing is wider than the screen');
        const watched = await run('document.getElementById("fd").textContent');
        check(!/No test states|not an alternative of/.test(watched), 'the findings say nothing of actions and invariants without a test');
        await shot('model-' + name);
        const isMadeOfParts = (e) => (e.heldParts || []).length > 0, leadsToOneClass = (e) => (e.code || []).some((c) => (c.classes || []).length === 1);
        const tapVariable = (element) => run('[].filter.call(document.querySelectorAll("#rv-md .mv-variable"), function (e) { return e.dataset.element === ' + JSON.stringify(element.id) + '; })[0].click()');
        const bareModel = models.find((model) => variablesOf(model).some((v) => !isMadeOfParts(v)));
        if (bareModel) {
          const showModel = (model) => run('(function () { var s = document.querySelector("#mv-bar select"); if (s) { s.value = ' + JSON.stringify(model.id) + '; s.onchange(); } })()');
          await showModel(bareModel); const bare = variablesOf(bareModel).find((v) => !isMadeOfParts(v)); await tapVariable(bare);
          check((await run('document.getElementById("mv-sheet").textContent')).includes(bare.sentence), 'a variable without parts says its sentence');
          await showModel(largest);
        }
        for (const variable of variables.filter(isMadeOfParts)) {
          const reached = partIdsUnder([variable]);
          await tapVariable(variable);
          const shown = await run('[].map.call(document.querySelectorAll("#mv-variable .vp-of-part"), function (e) { return e.dataset.part; })');
          check(shown.length === reached.size && shown.every((partId) => reached.has(partId)), variable.name + ' opens into its parts (' + shown.length + ' of ' + reached.size + ')');
          check(await run('(function () { var boxes = [].map.call(document.querySelectorAll("#mv-variable .vp-box"), function (e) { return e.getBoundingClientRect(); }); return document.documentElement.scrollWidth <= window.innerWidth && boxes.every(function (box, i) { return !i || box.top >= boxes[i - 1].bottom; }); })()'), 'no part covers another and nothing is wider than the screen');
          await shot('model-parts-' + variable.name + '-' + name);
          const references = [...reached].flatMap((partId) => nodesById[partId].fields.flatMap((f) => f.references || [])), drawnReferences = references.filter((reference) => reached.has(reference.part));
          const drawnFor = await run('({ markers: document.querySelectorAll("#mv-variable .vp-reference").length, arrows: document.querySelectorAll("#mv-variable .vp-arrow.reference").length, matchMarkers: document.querySelectorAll("#mv-variable .vp-match").length, matchLines: document.querySelectorAll("#mv-variable .vp-arrow.match").length })');
          check(drawnFor.markers === references.length && drawnFor.arrows === drawnReferences.length, 'every reference is told on its field and has an arrow (' + drawnFor.markers + ', ' + drawnFor.arrows + ')');
          const endsHere = [...reached].flatMap((partId) => nodesById[partId].fields.flatMap((f) => matchesOfField(matches, partId, f.name)));
          check(drawnFor.matchMarkers === endsHere.length && drawnFor.matchLines === matchesAmong(matches, reached).length, 'every match is told on its field and has a line when both fields are here (' + drawnFor.matchMarkers + ', ' + drawnFor.matchLines + ')');
          if (endsHere.length) {
            check(await run('[].every.call(document.querySelectorAll("#mv-variable .vp-match"), function (e) { var marker = e.getBoundingClientRect(), box = e.closest(".vp-box").getBoundingClientRect(); return marker.height - parseFloat(getComputedStyle(e, "::after").top) >= 40 && marker.right <= box.right; })'), 'a match is at least 40 px high to tap and stays in its box');
            const compared = await run('(function () { var e = document.querySelector("#mv-variable .vp-match"); e.click(); return { stateFunction: e.dataset.element, said: document.getElementById("mv-sheet").textContent }; })()');
            check(compared.said.includes(nodesById[compared.stateFunction].name), 'a tap on a match opens the state function that compares, ' + nodesById[compared.stateFunction].name);
            const comparing = nodesById[compared.stateFunction];
            if (comparing.cover) check(compared.said.includes(COVER_SENTENCES[comparing.cover]), 'and says that ' + comparing.name + ' is ' + comparing.cover);
            await shot('model-match-' + variable.name + '-' + name);
          }
          if (references.length) {
            check(await run('[].every.call(document.querySelectorAll("#mv-variable .vp-reference"), function (e) { var row = e.getBoundingClientRect(), after = getComputedStyle(e, "::after"); return row.height - parseFloat(after.top) >= 40; })'), 'a reference is at least 40 px high to tap');
            const stated = await run('(function () { var e = document.querySelector("#mv-variable .vp-reference"); e.click(); return { invariant: e.dataset.element, said: document.getElementById("mv-sheet").textContent, selected: document.querySelectorAll("#mv-variable .vp-reference.selected, #mv-variable .vp-arrow.selected").length }; })()');
            check(stated.said.includes(nodesById[stated.invariant].sentence) && stated.selected >= 1, 'a tap on a reference opens the invariant that states it, ' + nodesById[stated.invariant].name);
            await shot('model-reference-' + variable.name + '-' + name);
          }
          const implementedPart = [...reached].map((partId) => nodesById[partId]).find(leadsToOneClass);
          if (implementedPart) {
            await run('[].filter.call(document.querySelectorAll("#mv-variable .vp-of-part"), function (e) { return e.dataset.part === ' + JSON.stringify(implementedPart.id) + '; })[0].click()');
            check(await run('!!document.querySelector("#mv-sheet .mv-class")'), 'the part ' + implementedPart.name + ' says its code');
            if (implementedPart.place) { const written = implementedPart.place.file + ':' + implementedPart.place.line; check((await run('document.getElementById("mv-sheet").textContent')).includes(written), 'and where it is written, ' + written); }
          }
          await run('document.querySelector(".vp-back").click()');
          check(await run('document.getElementById("mv-variable").hidden && document.getElementById("mv-sheet").hidden && document.querySelector("#rv-md .mv-variable").offsetWidth > 0'), 'one tap leads back to the variables');
        }
        // All of it in one picture.
        await run('document.querySelector("[data-mode=full]").click()'); await sleep(200);
        const partIds = partIdsUnder(variables), whole = await run('[].flatMap.call(document.querySelectorAll("#mv-full .fs-box"), function (e) { return [e.dataset.element, e.dataset.box]; })');
        check(variables.every((v) => whole.includes(v.id)) && [...partIds].every((partId) => whole.includes(partId)), 'the whole state has every variable and every part (' + variables.length + ' and ' + partIds.size + ')');
        const uncovered = '(function () { var all = [].map.call(document.querySelectorAll("#mv-full .fs-box, #mv-full .fs-link"), function (e) { return e.getBoundingClientRect(); }); return all.every(function (a, i) { return all.every(function (b, j) { return i >= j || a.left >= b.right - .5 || b.left >= a.right - .5 || a.top >= b.bottom - .5 || b.top >= a.bottom - .5; }); }); })()';
        check(await run(uncovered), 'no box and no name of an arrow covers another');
        check(await run('[].every.call(document.querySelectorAll("#mv-full .fs-box"), function (e) { return e.scrollWidth <= e.clientWidth + 1; }) && document.documentElement.scrollWidth <= window.innerWidth'), 'every name fits its box and nothing is wider than the screen');
        const nameHeight = await run('14 * new DOMMatrix(getComputedStyle(document.querySelector("#mv-full .fs-drawing")).transform).a');
        check(nameHeight >= 10, 'the names can be read when it opens (' + nameHeight.toFixed(1) + ' px)');
        await shot('model-full-' + name);
        const references = [...partIds].flatMap((partId) => nodesById[partId].fields.flatMap((f) => (f.references || []).filter((reference) => partIds.has(reference.part))));
        check(await run('document.querySelectorAll("#mv-full .fs-link.reference").length') === references.length, 'every reference has an arrow with a name (' + references.length + ')');
        // The two switches in the bar: references drawn at opening, matches not.
        const drawnMatches = matchesAmong(matches, partIds);
        const switchSelector = (linkKind) => '.mv-kinds button[data-kind=' + linkKind + ']';
        const pressSwitch = async (linkKind) => { await run('document.querySelector("' + switchSelector(linkKind) + '").click()'); await sleep(200); };
        const drawnLines = () => run('(function () { var count = function (s) { return document.querySelectorAll("#mv-full " + s).length; }; return { reference: count(".vp-arrow.reference"), match: count(".vp-arrow.match"), referenceNames: count(".fs-link.reference"), matchNames: count(".fs-link.match"), holds: count(".fs-holds"), height: document.querySelector("#mv-full .fs-drawing svg").getAttribute("height") * 1 }; })()');
        const areDrawn = (lines, referenceCount, matchCount) => lines.reference === referenceCount && lines.referenceNames === referenceCount && lines.match === matchCount && lines.matchNames === matchCount && lines.holds === 1;
        const pressed = () => run('[].map.call(document.querySelectorAll(".mv-kinds button"), function (e) { return e.getAttribute("aria-pressed"); }).join()');
        check(await pressed() === 'true,false' && areDrawn(await drawnLines(), references.length, 0), 'at opening the references are drawn and the matches are not');
        check(await run('(function () { var bar = document.querySelector(".mv-bar").getBoundingClientRect(), all = [].map.call(document.querySelectorAll(".mv-bar select, .mv-bar button"), function (e) { return e.getBoundingClientRect(); }); return all.every(function (a, i) { return a.height >= 40 && a.left >= bar.left && a.right <= bar.right && a.top >= bar.top && a.bottom <= bar.bottom && all.every(function (b, j) { return i >= j || a.left >= b.right - .5 || b.left >= a.right - .5 || a.top >= b.bottom - .5 || b.top >= a.bottom - .5; }); }) && document.querySelector(".fs").getBoundingClientRect().top >= bar.bottom - .5; })()'), 'the switches and buttons of the bar are 40 px high, overlap nothing and leave the picture below');
        const withReferences = await drawnLines();
        await pressSwitch(LinkKind.Match);
        const withBoth = await drawnLines();
        check(await pressed() === 'true,true' && areDrawn(withBoth, references.length, drawnMatches.length), 'switched on, every match has a line with both names (' + drawnMatches.length + ')');
        check(withBoth.height >= withReferences.height, 'the layout makes room for the matches and takes it back (' + withReferences.height + ', ' + withBoth.height + ' px high)');
        check(await run(uncovered), 'with the matches, no box and no name covers another');
        await pressSwitch(LinkKind.Reference);
        check(areDrawn(await drawnLines(), 0, drawnMatches.length), 'the references are switched off alone');
        await pressSwitch(LinkKind.Match);
        check(areDrawn(await drawnLines(), 0, 0), 'with both off only the lines that say "holds" are left');
        await shot('model-full-bare-' + name);
        await pressSwitch(LinkKind.Reference); await pressSwitch(LinkKind.Match);
        check((await drawnLines()).height === withBoth.height, 'switched on again, the picture is as before');
        await run('document.querySelector("[data-mode=byVariable]").click()'); await run('document.querySelector("[data-mode=full]").click()'); await sleep(200);
        check(await pressed() === 'true,true', 'the switches keep their state from one mode to the other');
        await shot('model-full-matches-' + name);
        const throughBoxes = await run('(function () { var boxes = [].map.call(document.querySelectorAll("#mv-full .fs-box"), function (e) { return e.getBoundingClientRect(); }); return [].filter.call(document.querySelectorAll("#mv-full .vp-arrow"), function (line) { var toScreen = line.getScreenCTM(), length = line.getTotalLength(); for (var at = 0; at <= length; at += 4) { var p = line.getPointAtLength(at).matrixTransform(toScreen); if (boxes.some(function (b) { return p.x > b.left + 2 && p.x < b.right - 2 && p.y > b.top + 2 && p.y < b.bottom - 2; })) return true; } return false; }).length; })()');
        check(throughBoxes === 0, 'no line between two parts goes through a box');
        // As a finger or the mouse does it, where the picture is moved with the same gestures.
        const press = async (selector, moveBy = 0) => {
          const at = await run('(function () { var r = document.querySelector(' + JSON.stringify(selector) + ').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + 9 }; })()');
          await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: at.x, y: at.y, button: 'left', clickCount: 1 });
          if (moveBy) await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: at.x, y: at.y + moveBy, button: 'left', buttons: 1 });
          await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: at.x, y: at.y + moveBy, button: 'left', clickCount: 1 }); await sleep(500);
        };
        const place = () => run('document.querySelector("#mv-full .fs-drawing").style.transform');
        if (partIds.size) {
          const heading = '#mv-full .fs-part .vp-heading[aria-expanded]', fitted = await place();
          await press(heading); check(await run('document.querySelectorAll("#mv-full .vp-fields").length') === 1 && await run(uncovered), 'a tap on a part opens its fields and the others make room');
          await shot('model-full-opened-' + name);
          await press('#mv-full .vp-fields'); check(await run('!document.getElementById("mv-sheet").hidden'), 'a tap on the fields says more of the part');
          await run('document.querySelector(".mv-close").click()');
          await press(heading); check(await run('document.querySelectorAll("#mv-full .vp-fields").length') === 0, 'a tap on its name closes it again');
          // A drag of the empty ground moves the picture, one of a box moves that box.
          const ground = await run('(function () { var r = document.querySelector("#mv-full .fs").getBoundingClientRect(); for (var y = r.bottom - 4; y > r.top; y -= 8) for (var x = r.left + 3; x < r.right; x += 8) { var e = document.elementFromPoint(x, y); if (e && !e.closest(".fs-box, .fs-link") && e.closest(".fs")) return { x: x, y: y }; } return null; })()');
          await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: ground.x, y: ground.y, button: 'left', clickCount: 1 });
          await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: ground.x, y: ground.y - 60, button: 'left', buttons: 1 });
          await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: ground.x, y: ground.y - 60, button: 'left', clickCount: 1 }); await sleep(300);
          check(await place() !== fitted, 'a drag of the empty ground moves the picture');
          await run('document.querySelector(".mv-fit").click()'); await sleep(500); check(await place() === fitted, 'Fit shows it as it opened');
          // The box of a part with the most lines, moved by a drag.
          const draggedId = await run('(function () { var r = document.querySelector("#mv-full .fs").getBoundingClientRect(); var inView = [].filter.call(document.querySelectorAll("#mv-full .fs-part"), function (e) { var b = e.getBoundingClientRect(); return b.top > r.top && b.bottom < r.bottom - 100 && b.left >= r.left && b.right <= r.right; }); var named = inView.filter(function (e) { return e.querySelector(".vp-name").textContent === "WorkItem"; })[0]; return (named || inView[0]).dataset.box; })()');
          const dragged = 'document.querySelector("#mv-full [data-box=\\"' + draggedId + '\\"]")';
          const spot = () => run('(function () { var b = ' + dragged + '; var r = b.getBoundingClientRect(); return { left: parseFloat(b.style.left), top: parseFloat(b.style.top), x: r.left + r.width / 2, y: r.top + 9, scale: new DOMMatrix(getComputedStyle(document.querySelector("#mv-full .fs-drawing")).transform).a }; })()');
          // The lines with an end on the side of the box.
          const lineEnds = () => run('(function () { var b = ' + dragged + ', left = parseFloat(b.style.left), top = parseFloat(b.style.top), right = left + b.offsetWidth, bottom = top + b.offsetHeight; return [].flatMap.call(document.querySelectorAll("#mv-full .vp-arrow, #mv-full .fs-holds"), function (line) { return line.getAttribute("d").split("M").slice(1).map(function (piece) { var points = piece.split("L").map(function (p) { return p.trim().split(" ").map(Number); }); return [points[0], points[points.length - 1]].some(function (p) { return p[0] >= left - .5 && p[0] <= right + .5 && p[1] >= top - .5 && p[1] <= bottom + .5; }); }); }).filter(Boolean).length; })()');
          const byX = -40, byY = 90, before = await spot(), endsBefore = await lineEnds(), framedBefore = await place();
          const drag = async (type, x, y) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
          await drag('mousePressed', before.x, before.y); await drag('mouseMoved', before.x + byX / 2, before.y + byY / 2); await drag('mouseMoved', before.x + byX, before.y + byY); await drag('mouseReleased', before.x + byX, before.y + byY); await sleep(300);
          const after = await spot();
          check(Math.abs((after.left - before.left) * before.scale - byX) <= 2 && Math.abs((after.top - before.top) * before.scale - byY) <= 2 && await place() === framedBefore && await run('document.querySelectorAll("#mv-full .vp-fields").length') === 0, 'a box dragged ends where it was dropped, and the picture stays and nothing opens');
          check(endsBefore > 0 && await lineEnds() === endsBefore, 'its lines moved with it (' + endsBefore + ' ends)');
          await shot('model-full-moved-' + name);
          await pressSwitch(LinkKind.Match); await pressSwitch(LinkKind.Match);
          await run(dragged + '.querySelector(".vp-heading").click()'); await run(dragged + '.querySelector(".vp-heading").click()'); await sleep(300);
          await run('document.querySelector("[data-mode=byVariable]").click()'); await run('document.querySelector("[data-mode=full]").click()'); await sleep(300);
          const kept = await spot();
          check(kept.left === after.left && kept.top === after.top, 'it keeps its place through the switches, opening and closing it, and the other mode');
          await run('document.querySelector(".mv-fit").click()'); await sleep(500);
          const tidied = await spot();
          check(tidied.left === before.left && tidied.top === before.top && await lineEnds() === endsBefore, 'Fit puts it back where the layout has it');
          if (name === 'phone') {
            const touch = (type, x, y) => send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x, y, id: 0 }] });
            const at = await spot(), framed = await place();
            await touch('touchStart', at.x, at.y); await touch('touchMove', at.x, at.y - 50); await touch('touchEnd'); await sleep(300);
            check((await spot()).top === at.top && await place() !== framed, 'a finger that swipes over a box moves the picture');
            await run('document.querySelector(".mv-fit").click()'); await sleep(500);
            const rested = await spot(), still = await place();
            await touch('touchStart', rested.x, rested.y); await sleep(450); await touch('touchMove', rested.x, rested.y + 50); await touch('touchEnd'); await sleep(300);
            check(Math.abs(((await spot()).top - rested.top) * rested.scale - 50) <= 2 && await place() === still, 'a finger that rests on a box and then moves takes the box along');
            await run('document.querySelector(".mv-fit").click()'); await sleep(500);
          }
        }
        if (references.length || drawnMatches.length) check(await run('[].every.call(document.querySelectorAll("#mv-full .fs-link"), function (e) { return e.offsetHeight - 2 * parseFloat(getComputedStyle(e, "::after").top) >= 40; })'), 'the name of an arrow is at least 40 px high to tap');
        if (references.length) {
          await press('#mv-full .fs-link.reference');
          const invariant = nodesById[await run('document.querySelector("#mv-full .fs-link.reference").dataset.element')];
          check((await run('document.getElementById("mv-sheet").textContent')).includes(invariant.sentence), 'a tap on it opens the invariant that states it, ' + invariant.name);
          await shot('model-full-reference-' + name);
        }
        if (drawnMatches.length) {
          if (await pressed() !== 'true,true') await pressSwitch(LinkKind.Match);
          await run('(function () { var close = document.querySelector(".mv-close"); if (close) close.click(); document.querySelector(".mv-fit").click(); })()'); await sleep(500);
          const tapped = await run('(function () { var inView = [].filter.call(document.querySelectorAll("#mv-full .fs-link.match"), function (e) { var r = e.getBoundingClientRect(); return document.elementFromPoint(r.left + r.width / 2, r.top + 9) === e; })[0]; if (!inView) return null; inView.id = "check-match"; return inView.dataset.element; })()');
          check(!!tapped, 'a match is in view when it opens');
          if (tapped) {
            await press('#check-match');
            check((await run('document.getElementById("mv-sheet").textContent')).includes(nodesById[tapped].name) && await run('document.querySelectorAll("#mv-full .fs-link.selected").length') === 1, 'a tap on it opens the state function that compares, ' + nodesById[tapped].name + ', and marks this match alone');
            await shot('model-full-match-' + name);
            await pressSwitch(LinkKind.Match);
            check(await run('document.getElementById("mv-sheet").hidden && !document.querySelector("#mv-full .selected")'), 'switching its kind off deselects the match and closes the sheet');
          }
        }
        await run('document.querySelector("[data-mode=byVariable]").click()');
        const implemented = graph.nodes.find((n) => n.kind === 'part' && partIds.has(n.id) && leadsToOneClass(n));
        if (implemented) {
          await run('window.RV.modelFocus(' + JSON.stringify(implemented.id) + ')');
          if (isInTla) check(await run('!document.querySelector("#mv-sheet button.mv-class")'), 'the code of a part is named, and leads nowhere without a map');
          else await run('document.querySelector("#mv-sheet button.mv-class").click()');
          if (!isInTla) check(await until('!!document.querySelector("#pm-sheet h2") && document.getElementById("rv-om").className === ""', 'the class on the map', 400), 'the code of a part leads to its class on the map');
        }
      }
    }

    // A branch on its Map tab: boxes in the end, laid out in this browser as Node lays it out.
    await go('repo=' + repo + '&' + branch.hash);
    if (await until('!!(window.RV.exporting.current() && window.RV.exporting.current().g.base)', 'the branch ' + branch.id)) {
      await run('window.RV.tab(' + JSON.stringify(ReviewTab.Map) + ')');
      if (await run('window.RV.hasTab(' + JSON.stringify(ReviewTab.Map) + ')') && await until(boxes + ' > 0', 'the map of ' + branch.id, 400)) {
        check(await run(boxes) > 10, 'the Map tab of ' + branch.id + ' has boxes (' + await run(boxes) + ')');
        const mine = await run('JSON.stringify(window.RV.mapLayout())'), text = await run('window.RV.exporting.current().gtext');
        check(mine === JSON.stringify(await placeGraph(JSON.parse(text))), 'the layout worked out in the browser is the one Node gives (' + Math.round(mine.length / 1024) + ' KB, from ' + await run('window.RV.mapSource()') + ')');
        await sleep(300); await shot('map-' + name);
        // A layout that fails says so in one line, and the map comes back from the store.
        await run('window.RV.startMap(JSON.parse(window.RV.exporting.current().gtext), null, "{\\"nodes\\":")');
        check(await until('/^The map could not be laid out: ./.test((document.querySelector("#rv-om .pm-msg") || {}).textContent)', 'the line of a failed layout'), 'a failed layout is told in one line: "' + await run('(document.querySelector("#rv-om .pm-msg") || {}).textContent') + '"');
        await run('window.RV.startMap(JSON.parse(window.RV.exporting.current().gtext), null, window.RV.exporting.current().gtext)');
        await until(boxes + ' > 0', 'the map back');
      }
      check(await run('!document.querySelector(".ov-stats")'), 'a branch shows findings, not the overview');
    }

    await go('docs=rust');
    check(await until('document.querySelectorAll(".ap-tabs a").length === 3 && document.querySelector(".ap-tabs a.on").textContent === "Rust"', 'the documentation'), 'the documentation has a page per language');

    // The settings: a token is set through its field, never shown again, and removed.
    await go('settings');
    const field = '(function () { var f = document.querySelector("input[aria-label=\\"Token for ' + PLATFORM + '\\"]"); return f; })()';
    if (await until('!!' + field, 'the token field of ' + PLATFORM)) {
      check(await run(field + '.type === "password"'), 'the token field is a password field');
      check(!/environment variable|tokenEnv|Token variable/.test(await run('document.getElementById("mr-list").textContent')), 'the settings say nothing of environment variables');
      await run(field + '.scrollIntoView({ block: "center" })'); await sleep(200);
      await shot('settings-' + name);
      await run('(function () { var f = ' + field + '; f.value = ' + JSON.stringify(MARKER) + '; f.form.requestSubmit(); })()');
      await until('(function () { var p = (window.RV.settings && document.querySelector("input[aria-label=\\"Token for ' + PLATFORM + '\\"]")); return p && /token set/.test(p.closest(".st-item").textContent); })()', 'the token to be set');
      const listed = (await api('GET', 'platforms')).platforms.find((p) => p.name === PLATFORM);
      check(listed && listed.tokenSet === true, 'the token is set: tokenSet turns true');
      check(await run(field + '.value === ""'), 'the field is emptied after saving');
      check(!(await run('document.documentElement.outerHTML + JSON.stringify(localStorage) + JSON.stringify(sessionStorage)')).includes(MARKER), 'the token is nowhere in the page');
      await run('[].filter.call(document.querySelectorAll(".st-btn"), function (b) { return b.textContent === "Remove token"; })[0].click()'); await sleep(200);
      await run('[].filter.call(document.querySelectorAll(".st-confirm .st-btn"), function (b) { return b.textContent === "Remove"; })[0].click()');
      await until('(function () { var p = document.querySelector("input[aria-label=\\"Token for ' + PLATFORM + '\\"]"); return p && /token not set/.test(p.closest(".st-item").textContent); })()', 'the token to be removed');
      check((await api('GET', 'platforms')).platforms.find((p) => p.name === PLATFORM).tokenSet === false, 'the token is removed');
    }
    // A repository is turned off and on again from its row (PATCH api/repos/<name>).
    const toggle = async (label, on) => {
      await run('[].filter.call(document.querySelectorAll(".st-item"), function (i) { return i.querySelector(".st-name").textContent === ' + JSON.stringify(repo) + '; })[0].querySelector(".st-acts").querySelectorAll("button").forEach(function (b) { if (b.textContent === ' + JSON.stringify(label) + ') b.click(); })');
      await until('[].some.call(document.querySelectorAll(".st-item"), function (i) { return i.querySelector(".st-name").textContent === ' + JSON.stringify(repo) + ' && !!i.querySelector(".st-tag") === ' + !on + '; })', label);
      return (await api('GET', 'repos')).repos.find((r) => r.name === repo).enabled === on;
    };
    if (name === 'computer') check(await toggle('Disable', false) && await toggle('Enable', true), 'a repository is disabled and enabled again from the settings');
    await go('settings=signin');
    check(await until('/Sign-in is off|Provider/.test(document.getElementById("mr-list").textContent)', 'the sign-in settings'), 'the settings have a sign-in tab');
  }

  // Only the page, its worker and the endpoints are asked for (the browser asks for its icon itself).
  const others = asked.filter((u) => { const p = new URL(u); return p.origin !== origin || !(p.pathname === '/' || p.pathname === '/layout-worker.js' || p.pathname === '/favicon.ico' || p.pathname.startsWith('/api/')); });
  check(others.length === 0, 'nothing is asked for but /, /layout-worker.js and /api/ (' + asked.length + ' requests)' + (others.length ? ': ' + others.slice(0, 5).join(' ') : ''));
  check(asked.some((u) => new URL(u).pathname === '/layout-worker.js'), 'the layout worker is loaded from the service');

  // The page saved as one file, opened from disk: its map drawn from the layout it carries, and
  // nothing asked of the network.
  if (saved) {
    const file = path.join(profile, 'saved-page.html'), from = asked.length;
    fs.writeFileSync(file, saved);
    await send('Page.navigate', { url: pathToFileURL(file).href });
    if (await until('!!(document.body && document.body.classList.contains("rv-single") && window.RV && window.RV.mapSvg)', 'the saved page')) {
      await run('window.RV.tab(' + JSON.stringify(ReviewTab.Map) + ')');
      if (await run('window.RV.hasTab(' + JSON.stringify(ReviewTab.Map) + ')') && await until('!!window.RV.mapSvg()', 'the saved page\'s map')) check(await run('window.RV.mapSource()') === 'given', 'the page saved as one file opens from disk and draws its map from the layout it carries');
      if (await run('window.RV.hasTab(' + JSON.stringify(ReviewTab.Map) + ')')) check(await run(boxes) > 10, 'the saved page\'s Map tab has boxes (' + await run(boxes) + ')');
    }
    check(asked.slice(from).every((u) => u.startsWith('file:')), 'the saved page asks for nothing but its own file');
  }

  if (timing) {
    // From opening the branch on its Map tab to the map drawn, timed inside the page.
    const drawn = '(function () { var t0 = performance.now(), said = false; location.hash = ' + JSON.stringify('repo=' + repo + '&' + largest.hash) + '; return new Promise(function (ok) { (function look() { if (window.RV.exporting.current() && document.getElementById("rv-om").className === "") { var m = document.querySelector("#rv-om .pm-msg"); if (m && m.textContent === "Laying out the map…") said = true; if (' + boxes + ' > 0) return ok({ ms: Math.round(performance.now() - t0), from: window.RV.mapSource(), said: said }); } else if (window.RV.exporting.current()) window.RV.tab("om"); setTimeout(look, 10); })(); }); })()';
    for (const [name, width, height] of SIZES) {
      await device(name, width, height);
      await send('Emulation.setCPUThrottlingRate', { rate: name === 'phone' ? 4 : 1 });
      await send('Page.navigate', { url: base + '/#repos' }); await until('!!document.querySelector(".rp-row")', 'the repositories');
      await run('new Promise(function (ok) { var r = indexedDB.deleteDatabase("shape-layouts"); r.onsuccess = r.onerror = r.onblocked = function () { ok(true); }; })');
      for (const time of ['first', 'second']) {
        await send('Page.navigate', { url: base + '/#repos' }); await until('!!document.querySelector(".rp-row")', 'the repositories');
        const t = await run(drawn);
        console.log('time  ' + name + (name === 'phone' ? ' (4× slower processor)' : '') + ', ' + largest.id + ' (' + largest.classes + ' classes), ' + time + ' time: ' + t.ms + ' ms, from ' + t.from);
        check(t.from === (time === 'first' ? 'worker' : 'cache'), 'the ' + time + ' time the layout comes from the ' + (time === 'first' ? 'worker' : 'browser\'s store'));
        if (time === 'first') check(t.said, 'meanwhile the Map tab says it is laying out the map');
      }
    }
    await send('Emulation.setCPUThrottlingRate', { rate: 1 });
    // Chrome slows down only the page, not its workers: the worker's own time, to scale by hand.
    const alone = await run('fetch("api/repos/' + repo + '/' + largest.route + '").then(function (r) { return r.text(); }).then(function (text) { return new Promise(function (ok) { var w = new Worker("layout-worker.js"), t0 = performance.now(), first = 0; w.onmessage = function () { if (!first) { first = performance.now() - t0; t0 = performance.now(); w.postMessage({ id: 2, graph: text }); return; } w.terminate(); ok({ first: Math.round(first), again: Math.round(performance.now() - t0) }); }; w.postMessage({ id: 1, graph: text }); }); })');
    console.log('time  the worker alone, ' + largest.id + ' at full speed: ' + alone.first + ' ms with its start, ' + alone.again + ' ms once started');
  }
  check(errors.length === 0, 'no error in the console' + (errors.length ? ': ' + errors.slice(0, 3).join(' | ') : ''));
  ws.close();
} finally {
  await api('DELETE', 'platforms/' + PLATFORM).catch(() => {});
  clearTimeout(limit); proc.kill(); await sleep(500); fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
}
console.log(failed ? failed + ' check(s) failed' : 'all checks passed');
process.exit(failed ? 1 : 0);
