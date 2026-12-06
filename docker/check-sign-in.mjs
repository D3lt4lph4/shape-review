// Signs in to the running stack as the first account of .env, the way a browser would, and says
// what it sees: node docker/check-sign-in.mjs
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

if ((await get(app + '/data/repos.json')).status !== 401) fail('data is served without signing in');
let [res, at] = await follow(await get(app + '/'), app + '/');
const form = /<form[^>]*action="([^"]+)"/.exec(await res.text());
if (!form) fail('no sign-in form at ' + at + ' (HTTP ' + res.status + ')');
const post = await get(form[1].replace(/&amp;/g, '&'), { method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded' },
  body: new URLSearchParams({ username: env.SHAPE_USER, password: env.SHAPE_USER_PASSWORD }) });
[res, at] = await follow(post, at);
if (res.status !== 200 || !at.startsWith(app)) fail('after the password: HTTP ' + res.status + ' at ' + at + ' ' + (await res.text()).replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').slice(0, 300));
const status = await (await get(app + '/api/status')).json();
console.log('signed in:', JSON.stringify(status));
if (!status.user || !status.user.admin) fail('the first account is not an admin');
const run = async (route, body) => { const r = await get(app + '/api/' + route, body ? { method: 'POST', headers: { 'content-type': 'application/json', origin: app }, body: JSON.stringify(body) } : {}); return [r.status, await r.text()]; };
for (const a of process.argv.slice(2)) { const [route, json] = a.split('='); console.log(route, ...(await run(route, json && JSON.parse(json)))); }
