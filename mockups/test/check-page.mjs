// Drives the served review page in headless Chrome and checks what a reader would see, at a
// computer's width and at a phone's: node mockups/test/check-page.mjs [http://localhost:8777] [repo]
// It needs a server without sign-in (node mockups/serve.mjs) and Chrome; it is not part of node --test.
import { spawn } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path';
const base = (process.argv[2] || 'http://localhost:8777').replace(/\/$/, ''), repo = process.argv[3] || 'btlr';
const chromes = ['C:/Program Files (x86)/Google/Chrome/Application/chrome.exe', 'C:/Program Files/Google/Chrome/Application/chrome.exe', '/usr/bin/google-chrome', '/usr/bin/chromium'];
const chrome = process.env.CHROME || chromes.find((c) => fs.existsSync(c));
if (!chrome) { console.error('Chrome not found: set CHROME'); process.exit(2); }
const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'shape-check-')), port = 9300 + Math.floor(Math.random() * 500);
const proc = spawn(chrome, ['--headless=new', '--disable-gpu', '--remote-debugging-port=' + port, '--user-data-dir=' + profile, 'about:blank'], { stdio: 'ignore' });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
function check(ok, what) { console.log((ok ? 'ok    ' : 'FAILED ') + what); if (!ok) failed++; }
try {
  let target;
  for (let i = 0; i < 50 && !target; i++) { await sleep(200); try { target = (await (await fetch('http://127.0.0.1:' + port + '/json')).json()).find((t) => t.type === 'page'); } catch { /* not up yet */ } }
  const ws = new WebSocket(target.webSocketDebuggerUrl), waits = new Map(), errors = [];
  let id = 0;
  await new Promise((r) => { ws.onopen = r; });
  ws.onmessage = (m) => {
    const v = JSON.parse(m.data);
    if (v.id && waits.has(v.id)) { waits.get(v.id)(v); waits.delete(v.id); }
    if (v.method === 'Runtime.exceptionThrown') errors.push(v.params.exceptionDetails.exception?.description || v.params.exceptionDetails.text);
    if (v.method === 'Runtime.consoleAPICalled' && v.params.type === 'error') errors.push(v.params.args.map((a) => a.value).join(' '));
  };
  const send = (method, params = {}) => new Promise((r) => { waits.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  const run = async (expression) => { const v = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (v.result.exceptionDetails) throw new Error(v.result.exceptionDetails.exception?.description || 'evaluate failed'); return v.result.result.value; };
  const until = async (expression, what) => { for (let i = 0; i < 100; i++) { if (await run(expression)) return true; await sleep(150); } check(false, 'waited for ' + what); return false; };
  const go = async (hash) => { await run('location.hash = ' + JSON.stringify(hash)); await sleep(300); };
  await send('Runtime.enable'); await send('Page.enable');

  for (const [name, width, height] of [['computer', 1360, 860], ['phone', 390, 800]]) {
    console.log('--- ' + name + ' (' + width + ' wide)');
    await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: name === 'phone' });
    await send('Page.navigate', { url: base + '/#repos' });
    await until('!!document.querySelector(".rp-row")', 'the repositories');
    check(await run('document.querySelectorAll(".rp-row").length') > 0, 'the home lists repositories');
    const barTop = await run('document.getElementById("ap-bar").getBoundingClientRect().top');
    check(name === 'phone' ? barTop > height / 2 : barTop === 0, 'the bar is ' + (name === 'phone' ? 'along the bottom' : 'across the top'));
    check(await run('document.documentElement.scrollWidth <= window.innerWidth'), 'nothing is wider than the screen');

    await go('repo=' + repo);
    await until('!!document.querySelector(".mr-where")', 'the repository page');
    const hasProject = await run('!!document.querySelector(".pj-card")');
    check(hasProject, 'the repository page leads to the project on its target branch');
    const rows = await run('fetch("data/' + repo + '/index.json").then(function (r) { return r.json(); }).then(function (ix) { var names = [].map.call(document.querySelectorAll(".mr-row .mr-name"), function (e) { return e.textContent; }); return { n: ix.mrs.length, named: ix.mrs.every(function (m) { return names.some(function (t) { return t.indexOf(m.branch) === 0; }); }), withMr: ix.mrs.filter(function (m) { return m.kind === "mr" && m.number; }).length, shown: document.querySelectorAll(".mr-row .mr-req").length }; })');
    check(rows.named, 'every branch not yet merged is listed by its name (' + rows.n + ')');
    check(rows.withMr === rows.shown, 'a branch with a merge request carries it on its row (' + rows.shown + ')');
    check(await run('document.documentElement.scrollWidth <= window.innerWidth'), 'nothing is wider than the screen');

    await go('repo=' + repo + '&project');
    if (await until('!!(window.RV.exporting.current() && document.querySelector(".ov-stats"))', 'the project view')) {
      const subs = await run('[].map.call(document.querySelectorAll("#mr-sub button"), function (b) { return b.textContent; })');
      console.log('      projects: ' + (subs.join(', ') || '(one)'));
      check(await run('!window.RV.exporting.current().g.base'), 'the project view compares nothing');
      const first = await run('document.querySelector(".ov-stats b").textContent');
      check(+first > 0, 'the overview has numbers (' + first + ' modules)');
      if (subs.length > 1) {
        const before = await run('window.RV.exporting.current().g.nodes.length');
        await run('document.querySelectorAll("#mr-sub button")[1].click()'); await sleep(600);
        const after = await run('window.RV.exporting.current().g.nodes.length');
        check(after !== before && await run('window.RV.exporting.current().g.projects.length') === 1, 'choosing another project shows only that one (' + before + ' → ' + after + ' nodes)');
        check(await run('new Set(window.RV.exporting.current().g.nodes.filter(function (n) { return n.kind === "class"; }).map(function (n) { return n.project; })).size') === 1, 'no class of another project is left');
        await run('document.querySelectorAll("#mr-sub button")[0].click()'); await sleep(600);
      }
      const map = await run('(function () { var m = window.RV.mapSvg(); return m && { n: m.text.length, ok: new DOMParser().parseFromString(m.text, "image/svg+xml").getElementsByTagName("parsererror").length === 0, rects: (m.text.match(/<rect/g) || []).length }; })()');
      check(map && map.ok && map.rects > 10, 'the map exports as well-formed SVG (' + (map ? map.rects + ' boxes' : 'none') + ')');
      const mm = await run('window.RV.exporting.mermaid(window.RV.exporting.current().g)');
      check(/^flowchart LR\n  m0\["/.test(mm) && /-->\|\d+\| m\d+/.test(mm), 'the Mermaid text has modules and links');
      const md = await run('window.RV.exporting.markdown(window.RV.exporting.current())');
      check(/^# .+\n/.test(md) && /nothing compared/.test(md) && /## To watch/.test(md), 'the Markdown summary reads as a project');
      const page = await run('fetch(location.pathname).then(function (r) { return r.text(); }).then(function (app) { var t = window.RV.exporting.page(app, window.RV.exporting.current()); return { n: t.length, data: t.indexOf("window.RV_DATA = { graph: true }") > 0 && t.indexOf("id=\\"rv-graph\\"") > 0, before: t.indexOf("RV_DATA") < t.indexOf("<style>") }; })');
      check(page.data && page.before, 'the standalone page holds the graph (' + Math.round(page.n / 1024) + ' KB)');
      await run('document.querySelector(".mr-exp").click()'); await sleep(200);
      const items = await run('[].map.call(document.querySelectorAll(".mr-ex button"), function (b) { return b.firstChild.textContent + (b.disabled ? " (off)" : ""); })');
      check(items.length === 6 && !items.some((t) => / \(off\)$/.test(t)), 'the export menu offers ' + items.length + ' formats');
      await run('document.querySelector(".mr-exp").click()');
      const fd = await run('(function () { var r = document.getElementById("rv-fd").getBoundingClientRect(), o = document.getElementById("rv-om").getBoundingClientRect(); return { fdw: r.width, oml: o.left }; })()');
      check(name === 'phone' ? fd.oml === 0 : fd.fdw === 400 && fd.oml === 400, name === 'phone' ? 'tabs take the whole width' : 'the overview stays on the left of the map');
    }

    const mr = await run('fetch("data/' + repo + '/index.json").then(function (r) { return r.json(); }).then(function (i) { return i.mrs.length ? i.mrs[0].id : null; })');
    if (mr) {
      await go('repo=' + repo + '&mr=' + mr);
      if (await until('!!(window.RV.exporting.current() && window.RV.exporting.current().g.base && document.querySelector("#fd").children.length)', 'the merge request')) {
        check(await run('!document.querySelector(".ov-stats")'), 'a branch shows findings, not the overview');
        await run('document.querySelector(".mr-cur").click()'); await sleep(200);
        const box = await run('(function () { var b = document.querySelector(".mr-reqbox"); return b ? b.textContent : null; })()');
        check(box && /request|merge request/i.test(box), 'inside a branch, the panel says which merge request it has, or that it has none: "' + (box || '').slice(0, 60) + '"');
        await run('document.querySelector(".mr-cur").click()');
        const md = await run('window.RV.exporting.markdown(window.RV.exporting.current())');
        check(/compared with/.test(md) && /## Findings/.test(md), 'its Markdown summary reads as a comparison');
      }
    }
    await go('docs=rust');
    check(await until('document.querySelectorAll(".ap-tabs a").length === 3 && document.querySelector(".ap-tabs a.on").textContent === "Rust"', 'the documentation'), 'the documentation has a page per language');
    check(await run('document.documentElement.scrollWidth <= window.innerWidth'), 'nothing is wider than the screen');
    await go('settings=signin');
    check(await until('/Sign-in is off|Provider/.test(document.getElementById("mr-list").textContent)', 'the sign-in settings'), 'the settings have a sign-in tab');
  }
  check(errors.length === 0, 'no error in the console' + (errors.length ? ': ' + errors.slice(0, 3).join(' | ') : ''));
  ws.close();
} finally {
  proc.kill(); await sleep(300); fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
}
console.log(failed ? failed + ' check(s) failed' : 'all checks passed');
process.exit(failed ? 1 : 0);
