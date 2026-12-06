// Sign-in for serve.mjs through an OpenID Connect provider such as Keycloak: the OAuth2
// authorization code flow with PKCE, a signed ID token checked against the provider's keys, and a
// session cookie. See docs/docker.md.
//   GET /auth/login      sends the browser to the provider
//   GET /auth/callback   the provider's answer: exchanges the code, checks the ID token, opens a session
//   GET /auth/logout     closes the session, here and at the provider
// Settings (environment):
//   OIDC_ISSUER           the provider's issuer as the browser reaches it, e.g. http://localhost:8080/realms/shape
//   OIDC_INTERNAL_ISSUER  the same realm as this server reaches it (default: OIDC_ISSUER), e.g. http://keycloak:8080/realms/shape
//   OIDC_CLIENT_ID, OIDC_CLIENT_SECRET
//   OIDC_ADMIN_ROLE       the role that may change the settings and sync (default shape-admin)
// The issuer, client id, admin role and session length can be changed from the page's settings; they
// are then kept, with the list of who has signed in, in a state file that overrides the environment.
// The client secret only ever comes from the environment.
import crypto from 'node:crypto'; import fs from 'node:fs';

const LOGIN_S = 600, SKEW_S = 60, MAX_ENTRIES = 2000, HOURS = [8, 24, 168];
const NAME = /^[A-Za-z0-9._:-]{1,100}$/;
const b64 = (buf) => Buffer.from(buf).toString('base64url');
const rand = () => b64(crypto.randomBytes(32));

// The settings from the environment, or null when no provider is set. Throws on a half-set one.
export function oidcFromEnv(env, publicUrl) {
  if (!env.OIDC_ISSUER) return null;
  for (const k of ['OIDC_CLIENT_ID', 'OIDC_CLIENT_SECRET']) if (!env[k]) throw new Error(k + ' is not set');
  const clean = (u) => new URL(u).href.replace(/\/+$/, '');
  return {
    issuer: clean(env.OIDC_ISSUER), internal: clean(env.OIDC_INTERNAL_ISSUER || env.OIDC_ISSUER),
    clientId: env.OIDC_CLIENT_ID, clientSecret: env.OIDC_CLIENT_SECRET,
    adminRole: env.OIDC_ADMIN_ROLE || 'shape-admin', sessionHours: 8, publicUrl,
  };
}

// `stateFile`: where the settings changed from the page and the accounts seen are kept (optional).
export function createAuth(env, stateFile) {
  const secure = env.publicUrl.startsWith('https://');
  const redirectUri = env.publicUrl + '/auth/callback';
  const sessions = new Map(), pending = new Map();
  let found = null, keys = new Map(), keysAt = 0;
  let kept = { settings: null, accounts: {} };
  try { const v = JSON.parse(fs.readFileSync(stateFile, 'utf8')); if (v && typeof v === 'object') kept = { settings: v.settings || null, accounts: v.accounts || {} }; } catch { /* none yet */ }
  function persist() {
    if (!stateFile) return;
    try { fs.writeFileSync(stateFile + '.tmp', JSON.stringify(kept, null, 2)); fs.renameSync(stateFile + '.tmp', stateFile); } catch (e) { console.error('could not write ' + stateFile + ': ' + e.message); }
  }
  // The settings in force: the environment's, with what the page changed on top.
  function withSettings(v) {
    const c = { ...env, ...(v || {}) };
    // The same provider under another realm keeps the inner address the environment gave.
    if (c.issuer !== env.issuer) c.internal = new URL(c.issuer).origin === new URL(env.issuer).origin ? new URL(env.internal).origin + new URL(c.issuer).pathname.replace(/\/+$/, '') : c.issuer;
    return c;
  }
  let cfg;
  try { cfg = withSettings(kept.settings && checked(kept.settings)); } catch (e) { console.error('sign-in settings of ' + stateFile + ' ignored: ' + e.message); cfg = withSettings(null); }
  // Settings as the page sends them, checked; throws with one line saying what is wrong.
  function checked(v) {
    const bad = (why) => { const e = new Error(why); e.refused = true; return e; };
    let u; try { u = new URL(String(v.issuer)); } catch { throw bad('the issuer is the address of the realm, such as https://keycloak.example.com/realms/shape'); }
    if (!/^https?:$/.test(u.protocol) || u.username || u.password || u.search || u.hash || String(v.issuer).length > 300) throw bad('the issuer is a plain http or https address');
    if (typeof v.clientId !== 'string' || !NAME.test(v.clientId)) throw bad('the client id is letters, digits, . _ : and -');
    if (typeof v.adminRole !== 'string' || !NAME.test(v.adminRole)) throw bad('the role is letters, digits, . _ : and -');
    if (!HOURS.includes(v.sessionHours)) throw bad('the session lasts 8, 24 or 168 hours');
    return { issuer: u.href.replace(/\/+$/, ''), clientId: v.clientId, adminRole: v.adminRole, sessionHours: v.sessionHours };
  }

  async function getJson(url, init) {
    const res = await fetch(url, { redirect: 'error', signal: AbortSignal.timeout(10000), ...init });
    const text = await res.text();
    let v = null; try { v = JSON.parse(text); } catch { v = null; }
    if (!res.ok) throw new Error('HTTP ' + res.status + (v && (v.error_description || v.error) ? ': ' + (v.error_description || v.error) : ''));
    if (!v || typeof v !== 'object') throw new Error('not JSON');
    return v;
  }
  // The endpoints of the provider of settings `c`.
  function endpoints(c) {
    const inw = (u) => (c.internal !== c.issuer && u.startsWith(c.issuer) ? c.internal + u.slice(c.issuer.length) : u);
    return getJson(c.internal + '/.well-known/openid-configuration').then((d) => {
      if (d.issuer !== c.issuer) throw new Error('the provider calls itself ' + d.issuer + ', not ' + c.issuer);
      for (const k of ['authorization_endpoint', 'token_endpoint', 'jwks_uri']) if (typeof d[k] !== 'string') throw new Error('no ' + k);
      return { authorize: d.authorization_endpoint, token: inw(d.token_endpoint), jwks: inw(d.jwks_uri), end: d.end_session_endpoint || null };
    });
  }
  // Those of the provider in force, read once it answers (it may start after this server).
  function discover() {
    if (!found) { found = endpoints(cfg); found.catch(() => { found = null; }); }
    return found;
  }
  async function key(kid) {
    if (!keys.has(kid) && Date.now() - keysAt > 30000) {
      keysAt = Date.now();
      const set = await getJson((await discover()).jwks);
      keys = new Map((set.keys || []).filter((k) => k.kty === 'RSA' && k.kid && (!k.use || k.use === 'sig')).map((k) => [k.kid, crypto.createPublicKey({ key: k, format: 'jwk' })]));
    }
    return keys.get(kid) || null;
  }
  // The claims of a token signed by the provider (RS256), not expired; throws otherwise.
  async function verified(token) {
    const parts = String(token).split('.');
    if (parts.length !== 3) throw new Error('not a signed token');
    const head = JSON.parse(Buffer.from(parts[0], 'base64url')), claims = JSON.parse(Buffer.from(parts[1], 'base64url'));
    if (head.alg !== 'RS256' || typeof head.kid !== 'string') throw new Error('the token is not signed with RS256');
    const k = await key(head.kid);
    if (!k) throw new Error('the token is signed with an unknown key');
    if (!crypto.verify('RSA-SHA256', Buffer.from(parts[0] + '.' + parts[1]), k, Buffer.from(parts[2], 'base64url'))) throw new Error('the token signature is wrong');
    const now = Date.now() / 1000;
    if (claims.iss !== cfg.issuer) throw new Error('the token is from another issuer');
    if (typeof claims.exp !== 'number' || claims.exp + SKEW_S < now) throw new Error('the token has expired');
    if (typeof claims.nbf === 'number' && claims.nbf - SKEW_S > now) throw new Error('the token is not valid yet');
    return claims;
  }
  function roles(c) {
    const lists = [c.realm_access?.roles, c.resource_access?.[cfg.clientId]?.roles, c.roles];
    return lists.filter(Array.isArray).flat().filter((x) => typeof x === 'string');
  }

  function cookies(q) {
    const out = {};
    for (const part of (q.headers.cookie || '').split(';')) { const i = part.indexOf('='); if (i > 0) out[part.slice(0, i).trim()] = part.slice(i + 1).trim(); }
    return out;
  }
  const sessionS = () => cfg.sessionHours * 3600;
  const cookie = (name, value, maxAge) => name + '=' + value + '; Path=/; HttpOnly; SameSite=Lax; Max-Age=' + maxAge + (secure ? '; Secure' : '');
  function sweep(map) {
    const now = Date.now();
    for (const [k, v] of map) if (v.expires < now) map.delete(k);
    while (map.size >= MAX_ENTRIES) map.delete(map.keys().next().value);
  }
  function page(r, code, text, headers = {}) {
    r.writeHead(code, { 'content-type': 'text/plain; charset=utf-8', 'cache-control': 'no-store', 'x-content-type-options': 'nosniff', ...headers }); r.end(text);
  }
  const go = (r, to, set = []) => { r.writeHead(302, { location: to, 'cache-control': 'no-store', 'set-cookie': set }); r.end(); };

  // The signed-in user of a request, { sub, name, admin }, or null.
  function user(q) {
    const s = sessions.get(cookies(q).shape_sid || '');
    if (!s) return null;
    if (s.expires < Date.now()) { sessions.delete(cookies(q).shape_sid); return null; }
    return s.user;
  }

  async function login(q, r) {
    let d; try { d = await discover(); } catch (e) { return page(r, 503, 'Sign-in is not reachable yet (' + e.message + '). Try again in a moment.', { 'retry-after': '5' }); }
    const state = rand(), nonce = rand(), verifier = rand();
    sweep(pending); pending.set(state, { nonce, verifier, expires: Date.now() + LOGIN_S * 1000 });
    const u = new URL(d.authorize);
    for (const [k, v] of Object.entries({ response_type: 'code', client_id: cfg.clientId, redirect_uri: redirectUri, scope: 'openid profile', state, nonce,
      code_challenge: b64(crypto.createHash('sha256').update(verifier).digest()), code_challenge_method: 'S256' })) u.searchParams.set(k, v);
    go(r, u.href, [cookie('shape_login', state, LOGIN_S)]);
  }
  async function callback(q, r, params) {
    const clear = cookie('shape_login', '', 0);
    const state = params.get('state') || '', p = pending.get(state);
    pending.delete(state);
    // The answer must belong to a sign-in this very browser started.
    if (!p || p.expires < Date.now() || cookies(q).shape_login !== state) return go(r, '/auth/login', [clear]);
    if (params.get('error') || !params.get('code')) return page(r, 403, 'Sign-in was refused: ' + (params.get('error_description') || params.get('error') || 'no code').slice(0, 200), { 'set-cookie': [clear] });
    try {
      const d = await discover();
      const t = await getJson(d.token, { method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded' },
        body: new URLSearchParams({ grant_type: 'authorization_code', code: params.get('code'), redirect_uri: redirectUri, code_verifier: p.verifier, client_id: cfg.clientId, client_secret: cfg.clientSecret }) });
      const id = await verified(t.id_token);
      const aud = Array.isArray(id.aud) ? id.aud : [id.aud];
      if (!aud.includes(cfg.clientId) || (aud.length > 1 && id.azp !== cfg.clientId)) throw new Error('the token is for another client');
      if (id.nonce !== p.nonce) throw new Error('the token answers another sign-in');
      if (typeof id.sub !== 'string' || !id.sub) throw new Error('the token names nobody');
      // Roles: from the ID token, and from the access token when it is one of the provider's signed tokens for this client.
      let all = roles(id);
      try { const at = await verified(t.access_token); if (at.azp === cfg.clientId && at.sub === id.sub) all = all.concat(roles(at)); } catch { /* an opaque access token: no roles from it */ }
      const name = [id.preferred_username, id.name, id.email, id.sub].find((x) => typeof x === 'string' && x).slice(0, 80);
      const sid = rand(), admin = all.includes(cfg.adminRole);
      sweep(sessions);
      sessions.set(sid, { user: { sub: id.sub, name, admin }, idToken: t.id_token, expires: Date.now() + sessionS() * 1000 });
      // Who has signed in, for the settings page: the newest 500.
      delete kept.accounts[id.sub]; kept.accounts[id.sub] = { name, admin, last: new Date().toISOString() };
      for (const k of Object.keys(kept.accounts).slice(0, -500)) delete kept.accounts[k];
      persist();
      go(r, '/', [clear, cookie('shape_sid', sid, sessionS())]);
    } catch (e) {
      console.error('sign-in failed: ' + e.message + (process.env.SHAPE_DEBUG ? ' ' + e.stack : ''));
      page(r, 403, 'Sign-in failed: ' + e.message, { 'set-cookie': [clear] });
    }
  }
  async function logout(q, r) {
    const site = q.headers['sec-fetch-site'];
    if (site && site !== 'same-origin' && site !== 'none') return page(r, 403, 'refused');
    const sid = cookies(q).shape_sid || '', s = sessions.get(sid);
    sessions.delete(sid);
    let to = '/';
    try {
      const d = await discover();
      if (d.end && s) { const u = new URL(d.end); u.searchParams.set('id_token_hint', s.idToken); u.searchParams.set('post_logout_redirect_uri', cfg.publicUrl + '/'); to = u.href; }
    } catch { /* the provider is away: signed out here only */ }
    go(r, to, [cookie('shape_sid', '', 0)]);
  }

  // Answers a request below /auth/.
  function handle(q, r, p) {
    if (q.method !== 'GET') return page(r, 405, 'method not allowed');
    const params = new URLSearchParams((q.url.split('?')[1] || ''));
    const done = p === '/auth/login' ? login(q, r) : p === '/auth/callback' ? callback(q, r, params) : p === '/auth/logout' ? logout(q, r) : page(r, 404, 'not found');
    Promise.resolve(done).catch((e) => { console.error(e); if (!r.headersSent) page(r, 500, 'error'); });
  }
  // What the settings page shows: the provider in force, whether it answers, and who has signed in.
  async function info(me) {
    const reachable = await discover().then(() => true, () => false);
    const realm = /^(.*)\/realms\/([^/]+)$/.exec(cfg.issuer);
    return { ok: true, on: true, reachable,
      provider: { issuer: cfg.issuer, clientId: cfg.clientId, adminRole: cfg.adminRole, sessionHours: cfg.sessionHours, console: realm ? realm[1] + '/admin/' + realm[2] + '/console/' : null },
      accounts: Object.entries(kept.accounts).map(([sub, a]) => ({ name: a.name, admin: !!a.admin, last: a.last, you: !!me && sub === me.sub })).reverse() };
  }
  // Checks settings against their provider without changing anything: resolves with the issuer, or throws.
  async function check(v) {
    const c = withSettings(checked(v));
    try { await endpoints(c); } catch (e) { const err = new Error('the provider does not answer as ' + c.issuer + ': ' + e.message); err.refused = true; throw err; }
    return c.issuer;
  }
  // Checks, then keeps the settings: they apply from the next sign-in, and open sessions stay open.
  async function update(v) {
    await check(v);
    kept.settings = checked(v); persist();
    cfg = withSettings(kept.settings); found = null; keys = new Map(); keysAt = 0;
    return cfg.issuer;
  }
  return { handle, user, info, check, update };
}
