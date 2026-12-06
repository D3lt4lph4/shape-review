// Signs in to the running stack (`shape serve` behind Keycloak, docker-compose.yml) as the first
// account of .env, the way a browser would, checks that nothing is served before and that the
// account is an admin after, and calls the API routes given, signed in (see docs/api.md):
//   node docker/check-sign-in.mjs [<route> | <METHOD>:<route>[=<json body>]] ...
//   node docker/check-sign-in.mjs repos platforms POST:sync={}
import fs from 'node:fs'; import path from 'node:path'; import { fileURLToPath } from 'node:url';
const env = Object.fromEntries(fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '.env'), 'utf8')
  .split(/\r?\n/).filter((l) => /^[A-Z_]+=/.test(l)).map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1)]));
const app = env.SHAPE_PUBLIC_URL || 'http://localhost:' + (env.SHAPE_PORT || 8777);
const jars = new Map();
async function get(url, init = {}) {
  const origin = new URL(url).origin, jar = jars.get(origin) || jars.set(origin, new Map()).get(origin);
  const headers = { ...(init.headers || {}) };
  if (jar.size) headers.cookie = [...jar].map(([k, v]) => k + '=' + v).join('; ');
  const res = await fetch(url, { ...init, headers, redirect: 'manual', signal: AbortSignal.timeout(20000) });
  for (const c of res.headers.getSetCookie()) { const [pair] = c.split(';'), i = pair.indexOf('='); jar.set(pair.slice(0, i), pair.slice(i + 1)); }
  return res;
}
async function follow(res, from) { let at = from; for (let i = 0; i < 8 && res.status >= 300 && res.status < 400; i++) { at = new URL(res.headers.get('location'), at).href; res = await get(at); } return [res, at]; }
function fail(why) { console.error('FAILED: ' + why); process.exit(1); }

for (const route of ['/api/repos', '/api/status', '/layout-worker.js']) {
  if ((await get(app + route)).status !== 401) fail(route + ' is served without signing in');
}
const page = await get(app + '/');
if (page.status !== 302 || page.headers.get('location') !== '/auth/login') fail('the page does not send the browser to sign in (HTTP ' + page.status + ')');
let [res, at] = await follow(page, app + '/');
const form = /<form[^>]*action="([^"]+)"/.exec(await res.text());
if (!form) fail('no sign-in form at ' + at + ' (HTTP ' + res.status + ')');
const post = await get(form[1].replace(/&amp;/g, '&'), { method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded' },
  body: new URLSearchParams({ username: env.SHAPE_USER, password: env.SHAPE_USER_PASSWORD }) });
[res, at] = await follow(post, at);
if (res.status !== 200 || !at.startsWith(app)) fail('after the password: HTTP ' + res.status + ' at ' + at + ' ' + (await res.text()).replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').slice(0, 300));
const status = await (await get(app + '/api/status')).json();
console.log('signed in:', JSON.stringify(status));
if (!status.user || !status.user.admin) fail('the first account is not an admin');
// A write carries the page's origin and a JSON body, as the page sends them.
const run = async (method, route, body) => {
  const init = method === 'GET' ? {} : { method, headers: { origin: app, ...(body ? { 'content-type': 'application/json' } : {}) }, body: body ? JSON.stringify(body) : undefined };
  const r = await get(app + '/api/' + route, init);
  return [r.status, await r.text()];
};
for (const a of process.argv.slice(2)) {
  const m = /^(?:([A-Z]+):)?([^=]+)(?:=(.*))?$/s.exec(a);
  if (!m) fail('not a route: ' + a);
  const [, method = 'GET', route, json] = m;
  console.log(method, route, ...(await run(method, route, json && JSON.parse(json))));
}
