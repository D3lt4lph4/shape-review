// Serves the merged review page on this computer only: node mockups/serve.mjs [port]
//   GET /                     the review page
//   GET /data/<path>          a file below viewer/data (repos.json, repository folders, graph files)
//   GET|PUT /review/<folder>  the review state of viewer/data/<folder>/, kept in review.json beside its index.json
//   /api/...                  the settings and `shape sync`, run through the `shape` program (see API below)
//
//   /auth/...                sign-in through Keycloak or another OpenID Connect provider (auth.mjs), when set
//
// Without sign-in it answers only on 127.0.0.1. It answers only requests addressed to it by name
// (Host localhost:<port>, 127.0.0.1:<port> or the host of SHAPE_PUBLIC_URL: a page on another site
// that renames itself to this address, DNS rebinding, is refused), and takes writes only from its own page.
// Settings (environment; see docs/docker.md):
//   SHAPE_PORT        the port (else the first argument, else 8777)
//   SHAPE_BIND        the address to listen on (default 127.0.0.1); another one needs sign-in
//   SHAPE_PUBLIC_URL  the address browsers use (default http://localhost:<port>)
//   SHAPE_HOME        the home folder of shape: shape.toml, repos/, viewer/data (default: this project)
//   SHAPE_BIN         the shape program (default: target/release, target/debug, else cargo run)
//   OIDC_...          the sign-in provider, see auth.mjs
import http from 'node:http'; import fs from 'node:fs'; import path from 'node:path'; import crypto from 'node:crypto'; import { spawn } from 'node:child_process'; import { fileURLToPath } from 'node:url';
import { oidcFromEnv, createAuth } from './auth.mjs';
const here = path.dirname(fileURLToPath(import.meta.url)), root = path.resolve(here, '..');
const home = process.env.SHAPE_HOME ? path.resolve(process.env.SHAPE_HOME) : root, data = path.join(home, 'viewer', 'data');
const port = +process.env.SHAPE_PORT || +process.argv[2] || 8777, MAX = 1 << 20, API_MAX = 16 << 10;
const bind = process.env.SHAPE_BIND || '127.0.0.1';
const publicUrl = new URL(process.env.SHAPE_PUBLIC_URL || 'http://localhost:' + port).origin;
const TYPES = { '.json': 'application/json', '.html': 'text/html; charset=utf-8' };
const ORIGINS = new Set([publicUrl, 'http://localhost:' + port, 'http://127.0.0.1:' + port]);
const HOSTS = new Set([...ORIGINS].map((o) => new URL(o).host));
let auth = null;
try { const cfg = oidcFromEnv(process.env, publicUrl); auth = cfg && createAuth(cfg, path.join(home, 'auth.json')); } catch (e) { console.error('sign-in settings: ' + e.message); process.exit(1); }
if (!auth && !['127.0.0.1', '::1', 'localhost'].includes(bind)) { console.error('refusing to listen on ' + bind + ' without sign-in: set OIDC_ISSUER, OIDC_CLIENT_ID and OIDC_CLIENT_SECRET'); process.exit(1); }

// A path below viewer/data made of plain names (no `..`, no hidden files, no backslashes), or null.
function inData(rel) {
  const parts = rel.split('/');
  if (parts.some((p) => !/^[A-Za-z0-9_-][A-Za-z0-9._-]*$/.test(p))) return null;
  const f = path.resolve(data, ...parts);
  return f.startsWith(data + path.sep) ? f : null;
}
function send(r, code, body = '', type = 'text/plain') {
  r.writeHead(code, { 'content-type': type, 'cache-control': 'no-store', 'x-content-type-options': 'nosniff', 'x-frame-options': 'DENY' }); r.end(body);
}
function json(r, code, value) { send(r, code, typeof value === 'string' ? value : JSON.stringify(value), 'application/json'); }
function file(r, f) {
  if (!f || !fs.existsSync(f) || !fs.statSync(f).isFile()) return send(r, 404);
  send(r, 200, fs.readFileSync(f), TYPES[path.extname(f)] || 'application/octet-stream');
}
// A request from another web page carries its own Origin (and Sec-Fetch-Site: cross-site).
function sameOrigin(q, required) {
  const o = q.headers.origin, site = q.headers['sec-fetch-site'];
  if (site && site !== 'same-origin' && site !== 'none') return false;
  return o ? ORIGINS.has(o) : !required;
}
// The body of a write: JSON, from this page, small. Calls back with the parsed object, or answers.
function body(q, r, limit, done) {
  if (!sameOrigin(q, false)) return json(r, 403, { ok: false, error: 'refused: not from this page' });
  if (!/^application\/json\s*(;|$)/i.test(q.headers['content-type'] || '')) return json(r, 415, { ok: false, error: 'refused: the body must be application/json' });
  let text = '', size = 0, over = false;
  q.on('data', (c) => { size += c.length; if (size > limit) { if (!over) { over = true; json(r, 413, { ok: false, error: 'refused: body too large' }); q.destroy(); } } else text += c; });
  q.on('end', () => {
    if (over) return;
    let v; try { v = JSON.parse(text); } catch { return json(r, 400, { ok: false, error: 'refused: the body is not JSON' }); }
    if (!v || typeof v !== 'object' || Array.isArray(v)) return json(r, 400, { ok: false, error: 'refused: the body must be a JSON object' });
    done(v);
  });
}
// With sign-in each account has its own marks and notes, review.<account>.json; an account without
// any yet starts from the shared review.json.
function review(q, r, folder, user) {
  const dir = inData(folder), shared = dir && path.join(dir, 'review.json');
  if (!dir || !fs.existsSync(path.join(dir, 'index.json'))) return send(r, 404);
  const who = user && (/^[A-Za-z0-9_-]{1,64}$/.test(user.sub) ? user.sub : crypto.createHash('sha256').update(user.sub).digest('hex'));
  const f = who ? path.join(dir, 'review.' + who + '.json') : shared;
  if (q.method === 'GET') { const from = fs.existsSync(f) ? f : shared; return send(r, 200, fs.existsSync(from) ? fs.readFileSync(from) : '{}', TYPES['.json']); }
  if (q.method !== 'PUT') return send(r, 405);
  body(q, r, MAX, (state) => { fs.writeFileSync(f + '.tmp', JSON.stringify(state, null, 2)); fs.renameSync(f + '.tmp', f); send(r, 204); });
}

// ---------------------------------------------------------------------------------------------
// API: the settings (shape.toml) and `shape sync`, always through the `shape` program with
// --home set to this project, run without a shell and with every value as its own argument.
//   GET  /api/status            {ok, shape: "release"|"debug"|"cargo"|null, sync: {running}}
//   GET  /api/repos             `shape repo list --json` (without "home")
//   GET  /api/platforms         `shape platform list --json`
//   POST /api/repos/add         {name, source, platform?, project?, target?, lang?, branches?}
//   POST /api/repos/set         {name, source?, platform?, project?, target?, lang?, branches?, clear?: [field]}
//   POST /api/repos/enable      {name}            POST /api/repos/disable {name}
//   POST /api/repos/remove      {name, purge?}
//   POST /api/platforms/add     {name, kind, host?, tokenEnv?, cli?}
//   POST /api/platforms/remove  {name}
//   POST /api/sync              {names?: [name]}: starts `shape sync --json`; 409 while one runs
//   GET  /api/auth              the sign-in provider in force and who has signed in ({ok, on: false} without sign-in)
//   POST /api/auth/check        {issuer, clientId, adminRole, sessionHours}: does that provider answer?
//   POST /api/auth              the same fields: checked, then kept in <home>/auth.json for the next sign-in
//   GET  /api/sync              the events of the running (or last) sync as NDJSON, one per line,
//                               streamed until it ends, then {"event":"exit","code":n[,"error"]}
// Answers are shape's own JSON line ({"ok":true,...} or {"ok":false,"error":"..."}), passed on as
// it is; a field refused here gets {"ok":false,"error":"..."} too. Tokens never pass: a platform
// names the environment variable that holds one, and nothing here reads or returns its value.

// The program: the release build, else the debug build, else `cargo run`.
function shapeProgram() {
  if (process.env.SHAPE_BIN) return { kind: 'release', cmd: process.env.SHAPE_BIN, pre: [] };
  const exe = process.platform === 'win32' ? 'shape.exe' : 'shape';
  for (const kind of ['release', 'debug']) {
    const f = path.join(root, 'target', kind, exe);
    if (fs.existsSync(f)) return { kind, cmd: f, pre: [] };
  }
  if (fs.existsSync(path.join(root, 'Cargo.toml'))) return { kind: 'cargo', cmd: 'cargo', pre: ['run', '-q', '--release', '--'] };
  return null;
}
const NOT_BUILT = 'shape is not built and cargo was not found: run cargo build --release in ' + root;
function spawnShape(args) {
  const p = shapeProgram();
  if (!p) return null;
  return spawn(p.cmd, [...p.pre, '--home', home, ...args], { cwd: root, shell: false, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] });
}
function lastLine(text) { return text.split(/\r?\n/).map((l) => l.trim()).filter(Boolean).pop() || ''; }
// Runs one settings command and resolves with [http status, JSON text].
function runShape(args, limitMs = 120000) {
  return new Promise((resolve) => {
    const child = spawnShape(args);
    if (!child) return resolve([500, JSON.stringify({ ok: false, error: NOT_BUILT })]);
    let out = '', err = '', settled = false;
    const finish = (v) => { if (!settled) { settled = true; clearTimeout(timer); resolve(v); } };
    const timer = setTimeout(() => { child.kill(); finish([504, JSON.stringify({ ok: false, error: 'shape took longer than ' + limitMs / 1000 + ' s' })]); }, limitMs);
    child.stdout.on('data', (c) => { if (out.length < 4 << 20) out += c; });
    child.stderr.on('data', (c) => { err = (err + c).slice(-4000); });
    child.on('error', (e) => finish([500, JSON.stringify({ ok: false, error: e.code === 'ENOENT' ? NOT_BUILT : 'could not run shape: ' + e.message })]));
    child.on('close', (code) => {
      const line = lastLine(out);
      let v = null; try { v = JSON.parse(line); } catch { v = null; }
      if (v && typeof v.ok === 'boolean') return finish([v.ok ? 200 : 400, line]);
      finish([500, JSON.stringify({ ok: false, error: 'shape: ' + (lastLine(err) || 'exit code ' + code) })]);
    });
  });
}
// One settings command at a time, so that two never rewrite shape.toml together.
let chain = Promise.resolve();
function exclusive(fn) { const p = chain.then(fn, fn); chain = p.catch(() => {}); return p; }

// ---- fields: checked here as well as by shape ----
class Bad extends Error {}
const CONTROL = /[\u0000-\u001f\u007f]/;
const RULES = {
  name: [/^[a-z0-9][a-z0-9_-]{0,63}$/, 'a name is 1 to 64 lower-case letters, digits, - and _, starting with a letter or digit'],
  platform: [/^[a-z0-9][a-z0-9_.-]{0,63}$/, 'a platform is the name of one in the settings'],
  project: [/^[A-Za-z0-9_][A-Za-z0-9._-]*(\/[A-Za-z0-9_][A-Za-z0-9._-]*)+$/, 'a project is owner/name or group/.../name'],
  target: [/^[A-Za-z0-9_][A-Za-z0-9._\/-]{0,254}$/, 'a target is a branch name'],
  lang: [/^(java|rust|typescript)$/, 'a language is java, rust or typescript'],
  kind: [/^(github|gitlab|git)$/, 'a kind is github, gitlab or git'],
  host: [/^[A-Za-z0-9][A-Za-z0-9.-]{0,252}(:[0-9]{1,5})?$/, 'a host is a name, with a :port if needed'],
  tokenEnv: [/^[A-Za-z_][A-Za-z0-9_]{0,127}$/, 'the token variable is the NAME of an environment variable: letters, digits and _, not starting with a digit'],
};
const DEVICE = /^(con|prn|aux|nul|com[0-9]|lpt[0-9])$/;
function field(o, key, required) {
  const v = o[key];
  if (v === undefined || v === null || v === '') { if (required) throw new Bad(key + ' is needed'); return null; }
  if (typeof v !== 'string' || CONTROL.test(v) || !RULES[key][0].test(v)) throw new Bad(RULES[key][1]);
  if (key === 'name' && DEVICE.test(v)) throw new Bad('a name cannot be a Windows device name');
  if (key === 'target' && (v.includes('..') || v.includes('//') || v.endsWith('/') || v.endsWith('.lock'))) throw new Bad(RULES.target[1]);
  return v;
}
function source(o, required) {
  const v = o.source;
  if (v === undefined || v === null || v === '') { if (required) throw new Bad('source is needed'); return null; }
  const ok = typeof v === 'string' && v.length <= 2048 && !CONTROL.test(v) && !v.startsWith('-') &&
    (/^(ssh|https):\/\/[^/]/.test(v) || /^[A-Za-z0-9._-]+@[A-Za-z0-9.-]+:[^:]/.test(v) || /^[A-Za-z]:[\\/]/.test(v) || /^\\\\[^\\]/.test(v) || /^\/[^/]/.test(v));
  if (!ok) throw new Bad('a source is ssh://..., https://..., user@host:path or the absolute path of a folder');
  return v;
}
function flag(o, key) { const v = o[key]; if (v === undefined || v === null) return null; if (typeof v !== 'boolean') throw new Bad(key + ' is true or false'); return v; }
function only(o, keys) { const extra = Object.keys(o).filter((k) => !keys.includes(k)); if (extra.length) throw new Bad('unknown field: ' + extra[0]); }
function opt(args, name, value) { if (value !== null) args.push('--' + name + '=' + value); }

const WRITES = {
  'repos/add': (o) => {
    only(o, ['name', 'source', 'platform', 'project', 'target', 'lang', 'branches']);
    const a = ['repo', 'add', field(o, 'name', true), '--source=' + source(o, true)];
    opt(a, 'platform', field(o, 'platform')); opt(a, 'project', field(o, 'project')); opt(a, 'target', field(o, 'target'));
    opt(a, 'lang', field(o, 'lang')); opt(a, 'branches', flag(o, 'branches'));
    return a;
  },
  'repos/set': (o) => {
    only(o, ['name', 'source', 'platform', 'project', 'target', 'lang', 'branches', 'clear']);
    const a = ['repo', 'set', field(o, 'name', true)];
    opt(a, 'source', source(o)); opt(a, 'platform', field(o, 'platform')); opt(a, 'project', field(o, 'project'));
    opt(a, 'target', field(o, 'target')); opt(a, 'lang', field(o, 'lang')); opt(a, 'branches', flag(o, 'branches'));
    const clear = o.clear ?? [];
    if (!Array.isArray(clear) || clear.some((c) => !['platform', 'project', 'target', 'lang'].includes(c))) throw new Bad('clear lists platform, project, target or lang');
    for (const c of new Set(clear)) { if (o[c] != null && o[c] !== '') throw new Bad(c + ' is both set and cleared'); a.push('--clear=' + c); }
    return a;
  },
  'repos/enable': (o) => { only(o, ['name']); return ['repo', 'enable', field(o, 'name', true)]; },
  'repos/disable': (o) => { only(o, ['name']); return ['repo', 'disable', field(o, 'name', true)]; },
  'repos/remove': (o) => { only(o, ['name', 'purge']); const a = ['repo', 'remove', field(o, 'name', true)]; if (flag(o, 'purge')) a.push('--purge'); return a; },
  'platforms/add': (o) => {
    only(o, ['name', 'kind', 'host', 'tokenEnv', 'cli']);
    const kind = field(o, 'kind', true), a = ['platform', 'add', field(o, 'name', true), '--kind=' + kind];
    const host = field(o, 'host'), token = field(o, 'tokenEnv');
    if (kind === 'git' && (host || token)) throw new Bad('a git platform has no host and no token');
    opt(a, 'host', host); opt(a, 'token-env', token);
    if (flag(o, 'cli') === false) a.push('--no-cli');
    return a;
  },
  'platforms/remove': (o) => { only(o, ['name']); return ['platform', 'remove', field(o, 'name', true)]; },
};

// ---- sync: one at a time, its events kept so that a page opened later can follow it ----
let sync = null; // { running, lines: [], listeners: Set<response> }
function startSync(names) {
  const run = sync = { running: true, lines: [], listeners: new Set() };
  const push = (line) => { run.lines.push(line); for (const r of run.listeners) r.write(line + '\n'); };
  let ended = false, refused = false, err = '', rest = '', stopped = false;
  const finish = (code, error) => {
    if (stopped) return; stopped = true; clearTimeout(timer);
    const exit = { event: 'exit', code };
    if (error || (code && !ended && !refused)) exit.error = error || lastLine(err) || 'shape stopped with exit code ' + code;
    push(JSON.stringify(exit)); run.running = false;
    for (const r of run.listeners) r.end(); run.listeners.clear();
  };
  const child = spawnShape(['sync', ...names, '--json']);
  if (!child) { finish(1, NOT_BUILT); return; }
  const timer = setTimeout(() => child.kill(), 3 * 3600 * 1000);
  const take = (line) => {
    line = line.trim(); if (!line) return;
    let v; try { v = JSON.parse(line); } catch { return; }
    if (!v || typeof v !== 'object') return;
    if (v.event === 'end') ended = true;
    if (v.ok === false) refused = true;
    push(line);
  };
  child.stdout.on('data', (c) => { rest += c; const lines = rest.split('\n'); rest = lines.pop(); lines.forEach(take); });
  child.stderr.on('data', (c) => { err = (err + c).slice(-4000); });
  child.on('error', (e) => finish(1, e.code === 'ENOENT' ? NOT_BUILT : 'could not run shape: ' + e.message));
  child.on('close', (code) => { take(rest); finish(code ?? 1); });
}
function followSync(q, r) {
  r.writeHead(200, { 'content-type': 'application/x-ndjson', 'cache-control': 'no-store', 'x-content-type-options': 'nosniff' });
  if (!sync) return r.end(JSON.stringify({ event: 'idle' }) + '\n');
  for (const line of sync.lines) r.write(line + '\n');
  if (!sync.running) return r.end();
  const run = sync; run.listeners.add(r); q.on('close', () => run.listeners.delete(r));
}

function apiRoute(q, r, route, user) {
  if (!sameOrigin(q, q.method !== 'GET')) return json(r, 403, { ok: false, error: 'refused: not from this page' });
  if (q.method === 'GET' && route === 'status') {
    const status = { ok: true, shape: shapeProgram()?.kind || null, sync: { running: !!(sync && sync.running) } };
    if (user) status.user = { name: user.name, admin: user.admin };
    return json(r, 200, status);
  }
  // With sign-in, the settings and sync are for accounts with the admin role.
  if (user && !user.admin) return json(r, 403, { ok: false, error: 'refused: your account may not change the settings' });
  const answer = (work) => work.then((v) => json(r, 200, v), (e) => json(r, e.refused ? 400 : 500, { ok: false, error: e.message }));
  if (q.method === 'GET') {
    if (route === 'auth') return auth ? answer(auth.info(user)) : json(r, 200, { ok: true, on: false });
    if (route === 'sync') return followSync(q, r);
    if (route === 'repos') return exclusive(() => runShape(['repo', 'list', '--json'])).then(([code, text]) => {
      try { const v = JSON.parse(text); delete v.home; return json(r, code, v); } catch { return json(r, code, text); }
    });
    if (route === 'platforms') return exclusive(() => runShape(['platform', 'list', '--json'])).then(([code, text]) => json(r, code, text));
    return json(r, 404, { ok: false, error: 'no such route' });
  }
  if (q.method !== 'POST') return json(r, 405, { ok: false, error: 'method not allowed' });
  if (route === 'auth' || route === 'auth/check') {
    if (!auth) return json(r, 400, { ok: false, error: 'sign-in is off: it is turned on where the server is started' });
    return body(q, r, API_MAX, (o) => answer((route === 'auth' ? auth.update(o) : auth.check(o)).then((issuer) => ({ ok: true, issuer }))));
  }
  if (route !== 'sync' && !WRITES[route]) return json(r, 404, { ok: false, error: 'no such route' });
  body(q, r, API_MAX, (o) => {
    if (sync && sync.running) return json(r, 409, { ok: false, error: route === 'sync' ? 'a sync is already running' : 'a sync is running: change the settings once it ends' });
    let args;
    try {
      if (route === 'sync') {
        only(o, ['names']);
        const names = o.names ?? [];
        if (!Array.isArray(names) || names.length > 64) throw new Bad('names is a list of repository names');
        args = names.map((n) => field({ name: n }, 'name', true));
      } else args = [...WRITES[route](o), '--json'];
    } catch (e) { if (e instanceof Bad) return json(r, 400, { ok: false, error: e.message }); throw e; }
    if (route === 'sync') { startSync(args); return json(r, 202, { ok: true }); }
    exclusive(() => runShape(args)).then(([code, text]) => json(r, code, text));
  });
}

http.createServer((q, r) => {
  // Only requests addressed to this server: protects against DNS rebinding.
  if (!HOSTS.has(q.headers.host || '')) return send(r, 421, 'wrong host');
  let p; try { p = decodeURIComponent(q.url.split('?')[0]); } catch { return send(r, 400); }
  let user = null;
  if (auth) {
    if (p.startsWith('/auth/')) return auth.handle(q, r, p);
    user = auth.user(q);
    if (!user) {
      if (q.method === 'GET' && p === '/') { r.writeHead(302, { location: '/auth/login', 'cache-control': 'no-store' }); return r.end(); }
      return json(r, 401, { ok: false, error: 'sign in first' });
    }
  }
  if (p.startsWith('/api/')) return apiRoute(q, r, p.slice(5), user);
  const m = /^\/review\/([^/]+)$/.exec(p);
  if (m) return review(q, r, m[1], user);
  if (q.method !== 'GET') return send(r, 405);
  if (p === '/') return file(r, path.join(here, 'review-app.html'));
  if (p.startsWith('/data/')) return file(r, inData(p.slice(6)));
  send(r, 404);
}).listen(port, bind, () => console.log(publicUrl + '/' + (auth ? ' (sign-in on)' : '')));
