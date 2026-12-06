// Sign-in of serve.mjs against a stand-in OpenID Connect provider: node --test mockups/test/
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http'; import crypto from 'node:crypto'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path';
import { spawn } from 'node:child_process'; import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const { publicKey, privateKey } = crypto.generateKeyPairSync('rsa', { modulusLength: 2048 });
const other = crypto.generateKeyPairSync('rsa', { modulusLength: 2048 });
const b64 = (v) => Buffer.from(typeof v === 'string' ? v : JSON.stringify(v)).toString('base64url');
const CLIENT = 'shape-review', SECRET = 'test-secret';
// What the stand-in provider does at the next sign-in.
let mode = {};
let issuer, app, provider, server, home;
const codes = new Map();

function sign(claims, key = privateKey) {
  const head = b64({ alg: 'RS256', kid: 'k1', typ: 'JWT' }), body = b64(claims);
  return head + '.' + body + '.' + crypto.sign('RSA-SHA256', Buffer.from(head + '.' + body), key).toString('base64url');
}
function freePort() { return new Promise((res) => { const s = http.createServer().listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => res(p)); }); }); }

before(async () => {
  provider = http.createServer((q, r) => {
    const u = new URL(q.url, issuer), send = (code, v, h = {}) => { r.writeHead(code, { 'content-type': 'application/json', ...h }); r.end(JSON.stringify(v)); };
    if (u.pathname === '/realms/shape/.well-known/openid-configuration') return send(200, { issuer, authorization_endpoint: issuer + '/auth', token_endpoint: issuer + '/token', jwks_uri: issuer + '/certs', end_session_endpoint: issuer + '/logout' });
    if (u.pathname === '/realms/shape/certs') return send(200, { keys: [{ ...publicKey.export({ format: 'jwk' }), kid: 'k1', use: 'sig', alg: 'RS256' }] });
    if (u.pathname === '/realms/shape/auth') {
      const code = crypto.randomUUID();
      codes.set(code, { challenge: u.searchParams.get('code_challenge'), nonce: u.searchParams.get('nonce'), redirect: u.searchParams.get('redirect_uri') });
      return send(302, {}, { location: u.searchParams.get('redirect_uri') + '?code=' + code + '&state=' + encodeURIComponent(u.searchParams.get('state')) });
    }
    if (u.pathname === '/realms/shape/token' && q.method === 'POST') {
      let text = ''; q.on('data', (c) => { text += c; });
      return q.on('end', () => {
        const f = new URLSearchParams(text), c = codes.get(f.get('code')); codes.delete(f.get('code'));
        const pkce = c && crypto.createHash('sha256').update(f.get('code_verifier') || '').digest('base64url') === c.challenge;
        if (!c || !pkce || f.get('client_id') !== CLIENT || f.get('client_secret') !== SECRET || f.get('redirect_uri') !== c.redirect) return send(400, { error: 'invalid_grant' });
        const now = Math.floor(Date.now() / 1000), sub = mode.sub || 'u-1';
        const id = { iss: mode.iss || issuer, aud: mode.aud || CLIENT, sub, exp: now + (mode.expired ? -3600 : 300), iat: now, nonce: mode.nonce || c.nonce, preferred_username: mode.name || 'ann' };
        const access = { iss: issuer, aud: 'account', azp: CLIENT, sub, exp: now + 300, realm_access: { roles: mode.roles || [] } };
        send(200, { token_type: 'Bearer', id_token: sign(id, mode.badKey ? other.privateKey : privateKey), access_token: sign(access) });
      });
    }
    send(404, {});
  });
  await new Promise((res) => provider.listen(0, '127.0.0.1', res));
  issuer = 'http://127.0.0.1:' + provider.address().port + '/realms/shape';
  home = fs.mkdtempSync(path.join(os.tmpdir(), 'shape-auth-'));
  fs.mkdirSync(path.join(home, 'viewer', 'data', 'demo'), { recursive: true });
  fs.writeFileSync(path.join(home, 'viewer', 'data', 'demo', 'index.json'), '{}');
  fs.writeFileSync(path.join(home, 'viewer', 'data', 'repos.json'), '{"version":1,"repos":[]}');
  const port = await freePort(); app = 'http://127.0.0.1:' + port;
  server = spawn(process.execPath, [path.join(here, '..', 'serve.mjs')], { stdio: ['ignore', 'pipe', 'inherit'],
    env: { ...process.env, SHAPE_PORT: String(port), SHAPE_PUBLIC_URL: app, SHAPE_HOME: home, SHAPE_BIN: path.join(home, 'no-shape'),
           OIDC_ISSUER: issuer, OIDC_CLIENT_ID: CLIENT, OIDC_CLIENT_SECRET: SECRET } });
  await new Promise((res, rej) => { server.stdout.once('data', res); server.once('exit', (c) => rej(new Error('serve.mjs stopped: ' + c))); });
});
after(() => { server?.kill(); provider?.close(); fs.rmSync(home, { recursive: true, force: true }); });

// A browser in small: keeps cookies, follows the sign-in redirects by hand.
function browser() {
  const jar = new Map();
  async function get(url, init = {}) {
    const headers = { ...(init.headers || {}) };
    if (url.startsWith(app) && jar.size) headers.cookie = [...jar].map(([k, v]) => k + '=' + v).join('; ');
    const res = await fetch(url, { ...init, headers, redirect: 'manual' });
    for (const c of res.headers.getSetCookie()) { const [pair] = c.split(';'), i = pair.indexOf('='); if (/Max-Age=0/.test(c)) jar.delete(pair.slice(0, i)); else jar.set(pair.slice(0, i), pair.slice(i + 1)); }
    return res;
  }
  async function follow(url) { let res = await get(url); for (let i = 0; i < 6 && res.status === 302; i++) res = await get(new URL(res.headers.get('location'), url).href); return res; }
  return { get, follow, jar, signIn: (m = {}) => { mode = m; return follow(app + '/'); } };
}

test('nothing is served without signing in', async () => {
  const b = browser();
  assert.equal((await b.get(app + '/')).headers.get('location'), '/auth/login');
  for (const p of ['/data/repos.json', '/api/status', '/api/repos', '/review/demo']) assert.equal((await b.get(app + p)).status, 401, p);
});

test('signing in opens a session and shows the page', async () => {
  const b = browser(), res = await b.signIn({ roles: ['shape-admin'] });
  assert.equal(res.status, 200);
  assert.match(await res.text(), /Shape Review/);
  assert.ok(b.jar.has('shape_sid') && !b.jar.has('shape_login'));
  assert.deepEqual((await (await b.get(app + '/api/status')).json()).user, { name: 'ann', admin: true });
  assert.equal((await b.get(app + '/data/repos.json')).status, 200);
});

test('an account without the admin role reads but cannot change settings or sync', async () => {
  const b = browser(); await b.signIn({ sub: 'u-2', name: 'bob', roles: ['other'] });
  assert.deepEqual((await (await b.get(app + '/api/status')).json()).user, { name: 'bob', admin: false });
  assert.equal((await b.get(app + '/api/repos')).status, 403);
  const post = await b.get(app + '/api/sync', { method: 'POST', headers: { 'content-type': 'application/json', origin: app }, body: '{}' });
  assert.equal(post.status, 403);
});

test('review marks are kept per account', async () => {
  const a = browser(), b = browser();
  await a.signIn({ sub: 'u-1' }); await b.signIn({ sub: 'u-2' });
  const put = await a.get(app + '/review/demo', { method: 'PUT', headers: { 'content-type': 'application/json', origin: app }, body: '{"mr-1":{"reviewed":"abc"}}' });
  assert.equal(put.status, 204);
  assert.deepEqual(await (await a.get(app + '/review/demo')).json(), { 'mr-1': { reviewed: 'abc' } });
  assert.deepEqual(await (await b.get(app + '/review/demo')).json(), {});
  assert.ok(fs.existsSync(path.join(home, 'viewer', 'data', 'demo', 'review.u-1.json')));
});

test('a token that is forged, for someone else, expired or replayed is refused', async () => {
  for (const m of [{ badKey: true }, { aud: 'another-client' }, { iss: 'http://evil.example/realms/shape' }, { expired: true }, { nonce: 'replayed' }]) {
    const b = browser(), res = await b.signIn(m);
    assert.equal(res.status, 403, JSON.stringify(m));
    assert.ok(!b.jar.has('shape_sid'));
  }
});

test('an answer for a sign-in this browser did not start is not accepted', async () => {
  const victim = browser(), attacker = browser(); mode = {};
  // The attacker starts a sign-in and hands its callback address to the victim.
  const start = await attacker.get(app + '/auth/login'), back = await fetch(start.headers.get('location'), { redirect: 'manual' });
  const res = await victim.get(back.headers.get('location'));
  assert.equal(res.headers.get('location'), '/auth/login');
  assert.ok(!victim.jar.has('shape_sid'));
});

test('signing out ends the session here and at the provider', async () => {
  const b = browser(); await b.signIn({});
  const out = await b.get(app + '/auth/logout');
  assert.match(out.headers.get('location'), /\/realms\/shape\/logout\?id_token_hint=/);
  assert.equal((await b.get(app + '/api/status')).status, 401);
});

test('a write from another site is refused even when signed in', async () => {
  const b = browser(); await b.signIn({ roles: ['shape-admin'] });
  const res = await b.get(app + '/api/sync', { method: 'POST', headers: { 'content-type': 'application/json', origin: 'http://evil.example' }, body: '{}' });
  assert.equal(res.status, 403);
});

test('the sign-in settings are shown, checked and changed by an admin only', async () => {
  const admin = browser(), other = browser();
  await admin.signIn({ sub: 'u-9', name: 'root', roles: ['shape-admin'] }); await other.signIn({ sub: 'u-2', name: 'bob' });
  const post = (b, route, body) => b.get(app + '/api/' + route, { method: 'POST', headers: { 'content-type': 'application/json', origin: app }, body: JSON.stringify(body) });
  assert.equal((await other.get(app + '/api/auth')).status, 403);
  const info = await (await admin.get(app + '/api/auth')).json();
  assert.equal(info.on, true); assert.equal(info.reachable, true);
  assert.deepEqual(info.provider, { issuer, clientId: CLIENT, adminRole: 'shape-admin', sessionHours: 8, console: issuer.replace('/realms/shape', '/admin/shape/console/') });
  assert.deepEqual(info.accounts.find((a) => a.you).name, 'root');
  assert.ok(!JSON.stringify(info).includes(SECRET));
  const now = { issuer, clientId: CLIENT, adminRole: 'shape-admin', sessionHours: 8 };
  assert.equal((await post(other, 'auth', now)).status, 403);
  // A provider that does not answer, or a field that is not what it should be, changes nothing.
  for (const bad of [{ ...now, issuer: 'http://127.0.0.1:9/realms/none' }, { ...now, issuer: 'ftp://x/realms/shape' }, { ...now, adminRole: 'two words' }, { ...now, sessionHours: 5 }]) {
    assert.equal((await post(admin, 'auth', bad)).status, 400, JSON.stringify(bad));
    assert.equal((await post(admin, 'auth/check', bad)).status, 400);
  }
  assert.ok(!fs.existsSync(path.join(home, 'auth.json')) || !JSON.parse(fs.readFileSync(path.join(home, 'auth.json'), 'utf8')).settings);
  assert.equal((await post(admin, 'auth/check', now)).status, 200);
  // Another admin role applies from the next sign-in; the open session keeps what it had.
  assert.equal((await post(admin, 'auth', { ...now, adminRole: 'boss', sessionHours: 24 })).status, 200);
  assert.equal(JSON.parse(fs.readFileSync(path.join(home, 'auth.json'), 'utf8')).settings.adminRole, 'boss');
  assert.equal((await (await admin.get(app + '/api/status')).json()).user.admin, true);
  const next = browser(); await next.signIn({ sub: 'u-9', name: 'root', roles: ['shape-admin'] });
  assert.equal((await (await next.get(app + '/api/status')).json()).user.admin, false);
  const boss = browser(); await boss.signIn({ sub: 'u-7', name: 'eve', roles: ['boss'] });
  assert.equal((await (await boss.get(app + '/api/status')).json()).user.admin, true);
  assert.equal((await post(boss, 'auth', now)).status, 200);
});
