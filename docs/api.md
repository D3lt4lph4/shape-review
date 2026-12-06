# The service and its API

`shape serve` is the one backend of Shape Review. It serves the review page and a JSON API under `/api/`, keeps its state in the database (see `docker.md`), and runs the sync and the comparisons. Nothing else serves files: the page reads only the endpoints below.

```
shape serve [--port <n>] [--bind <address>] [--public-url <url>] [--page <folder>] [--home <folder>] [--database-url <url>]
```

Each option falls back on a variable: `SHAPE_PORT` (default 8777), `SHAPE_BIND` (default `127.0.0.1`), `SHAPE_PUBLIC_URL` (default `http://localhost:<port>`), `SHAPE_HOME`, `SHAPE_DATABASE_URL`. The service does not start without its database; it waits 30 s for it. Without sign-in it refuses to listen anywhere but on `127.0.0.1`, `::1` or `localhost`. `--page <folder>` reads `review-app.html` from that folder on every request instead of the copy built into the program, and `layout-worker.js` from it too when it is there (else the built-in worker).

## What is served besides the API

| request | answer |
|---|---|
| `GET /` | the review page (`mockups/review-app.html`, built into the program) |
| `GET /layout-worker.js` | the script the page lays out its maps with, in a Web Worker (built in too). `Cache-Control: no-cache` and an `ETag` of its content: `304` while the browser's copy is the same |
| `GET /auth/login`, `/auth/callback`, `/auth/logout` | sign-in itself, only when sign-in is on (see `docker.md`); `404` otherwise |

Anything else is `404` (`405` for a method other than `GET`). Files of the home folder are never served. Every answer carries `Cache-Control: no-store` (except the worker), `X-Content-Type-Options: nosniff` and `X-Frame-Options: DENY`.

## What every request goes through

- **Host.** The `Host` header must be the public address's host or `localhost:<port>` or `127.0.0.1:<port>`, else `421` (plain text `wrong host`). This stops DNS rebinding.
- **Origin.** A request to `/api/` that carries `Sec-Fetch-Site` must have `same-origin` or `none`, and one that carries `Origin` must name one of the service's own origins, else `403 refused: not from this page`. A write (any method but `GET`) must carry an `Origin`, even from a program.
- **Sign-in.** With sign-in on, a request without a session gets `302 /auth/login` for `GET /` and `401 {"ok":false,"error":"sign in first"}` for everything else, `/api/` included. With sign-in off there are no accounts: everybody counts as an admin, and the review marks are the shared ones.
- **Admin.** The routes marked admin below answer `403 {"ok":false,"error":"refused: your account may not change the settings"}` to a signed-in account without the admin role.
- **Bodies.** A route that takes a body needs it to be `Content-Type: application/json` (`415 refused: the body must be application/json`), at most the route's limit (`413 refused: body too large`), valid JSON (`400 refused: the body is not JSON`) and an object (`400 refused: the body must be a JSON object`). An unknown field in a body of the settings is refused (`400 unknown field: <name>`).
- **Names.** A name in a path (repository, branch id, platform) is letters, digits, `.`, `_` and `-`, not starting with `.`: else `400 bad name in the path`. A path that is not a route is `404 no such route`; a route with another method `405 method not allowed`.
- **Failures.** Every error answer is `{"ok": false, "error": "<one line>"}`. A database that fails is `500 the database is not reachable` (the details go to the service's error output only, never with the password). A route that panics is `500 the service failed on this request`.
- **Load.** At most 64 requests are answered at once, besides the followers of the sync (at most 16 at once): past that, `503 the service is busy: try again in a moment` with `Retry-After: 5`. A slow client is only partly bounded (see "Limits"). A request that waits for a comparison holds one of the 64.

Every success answer is JSON with `"ok": true` unless it is a file (a graph, the review state) or has no body (`204`).

## Status and sign-in

### `GET /api/status`

Anyone signed in. Whether the service answers, whether a sync runs, and whether the database answers now.

```json
{ "ok": true, "shape": "serve", "sync": { "running": false }, "database": true }
```

With sign-in on there is also `"user": { "name": "Ann", "admin": true }`. The Docker health check calls this route and accepts `200` or `401`.

### `GET /api/auth`

Admin. The sign-in provider in force, whether it answers, and who has signed in (newest first, `you` marks the caller).

```json
{ "ok": true, "on": true, "reachable": true,
  "provider": { "issuer": "http://localhost:8080/realms/shape", "clientId": "shape-review",
                "adminRole": "shape-admin", "sessionHours": 8,
                "console": "http://localhost:8080/admin/shape/console/" },
  "accounts": [ { "name": "Ann", "admin": true, "last": "2026-12-06T08:00:00Z", "you": true } ] }
```

`console` is the provider's admin console when the issuer ends in `/realms/<name>`, else `null`. Without sign-in the answer is `{"ok":true,"on":false}`. The database keeps the last 500 accounts.

### `POST /api/auth/check` and `POST /api/auth`

Admin. Body (at most 16 KiB), the same for both:

```json
{ "issuer": "https://keycloak.example.com/realms/shape", "clientId": "shape-review",
  "adminRole": "shape-admin", "sessionHours": 24 }
```

`issuer` is a plain `http` or `https` address (at most 300 characters); `clientId` and `adminRole` are 1 to 100 letters, digits, `.`, `_`, `:` or `-`; `sessionHours` is 8, 24 or 168. `check` asks the provider for its endpoints and changes nothing; `POST /api/auth` checks, then keeps the settings in the database, to apply from the next sign-in (open sessions stay open). Answer: `{"ok":true,"issuer":"<the issuer as kept>"}`. Errors: `400` with the one line saying what is wrong (a field refused, or `the provider does not answer as <issuer>: <why>`), and `400 sign-in is off: it is turned on where the server is started` without sign-in. The client secret is never part of it: it comes from `OIDC_CLIENT_SECRET`.

## Repositories

A repository is listed from its last sync result, and its settings are the ones of `docs/repositories.md`.

### `GET /api/repos`

Anyone signed in. The last sync result of every repository, in the order of the settings, and when one was last written. An admin also gets each repository's `settings`.

```json
{ "ok": true, "updated": "2026-12-06T08:00:00Z",
  "repos": [ {
    "name": "alpha", "enabled": true,
    "platform": { "name": "gitlab.com", "kind": "gitlab", "host": "gitlab.com" },
    "project": "team/alpha", "source": "https://example.com/team/alpha.git", "sourceKind": "url",
    "target": "main", "folder": "alpha",
    "lastSync": "2026-12-06T07:59:10Z", "lastOk": "2026-12-06T07:59:10Z", "outcome": "ok", "error": null,
    "via": "git", "note": null, "open": 4, "mrs": 0, "branches": 4, "changed": 4, "failed": 0,
    "classes": 177, "modules": 9, "seconds": 68.7,
    "settings": { "platform": null, "project": null, "target": "main", "lang": "rust", "branches": true,
                  "resolved": { "platform": { "name": "gitlab.com", "kind": "gitlab", "host": "gitlab.com" },
                                "platformInferred": true, "project": "team/alpha" },
                  "mirror": "repos/alpha.git", "mirrorExists": true } } ] }
```

The fields of an entry are those of "The last sync result" in `repositories.md`. A repository never synced has an empty result (`outcome` is `null`, the counts 0). `settings` is the repository as `repo list --json` shows it, without the fields the entry has already (`name`, `enabled`, `source`, `sourceKind`, `folder`); when the settings cannot be read, the answer has `settingsError` instead. With no repository: `{"ok":true,"repos":[]}`. Errors: `500` for the database.

### `POST /api/repos`

Admin. Adds a repository. Body (at most 16 KiB):

```json
{ "name": "alpha", "source": "https://example.com/team/alpha.git", "platform": "work",
  "project": "team/alpha", "target": "main", "lang": "rust", "branches": true, "enabled": true }
```

`name` and `source` are needed. `source` is at most 2048 bytes: `ssh://...`, `https://...`, `user@host:path` or the absolute path of a folder (a relative path is refused); the other fields are as in `repositories.md` (`lang` is `java`, `rust` or `typescript`; `branches` and `enabled` default to true). A field left out, `null` or empty is not set. Answer: `{"ok":true,"repo":R}`, R as `repo list --json` shows it (with `resolved`, `mirror`, `mirrorExists`, `folder`).

Errors: `400` with the reason (a field refused, `there is already a repository called `alpha``, `there is no platform called `nope``), `409 a sync is running: change the settings once it ends`.

### `PATCH /api/repos/{name}`

Admin. Changes a repository. Body: any of `source`, `platform`, `project`, `target`, `lang`, `branches`, `enabled`, and `clear`, a list of `platform`, `project`, `target`, `lang` to put back to their default (a field both set and cleared is refused). Answer: `{"ok":true,"repo":R}`. Errors: `400` (`there is no repository called `zz``, or a field refused), `409` while a sync runs.

### `DELETE /api/repos/{name}`

Admin. Stops following a repository. `?purge=true` also deletes its mirror, its data folder and the reader's marks; `?purge=false` or no query keeps them (adding the repository again finds its marks). Any other query is `400 the only query is purge=true or purge=false`.

```json
{ "ok": true, "repo": { "name": "alpha", "...": "..." }, "removed": ["repos/alpha.git", "viewer/data/alpha"] }
```

`removed` lists what a purge deleted, written from the home folder; it is `[]` without `purge`. Errors: `400` for an unknown repository, `409` while a sync runs.

## Branches and graphs

These read what the last sync wrote to the data folder. `{name}` must be a repository of the settings, else `404 no such repository`.

### `GET /api/repos/{name}/branches`

Anyone signed in. The repository's `index.json` (described in `mr-index.md`, with the additions of `repositories.md`) with `"ok": true` added. Before its first sync there is none, and the answer has the same shape with nothing listed:

```json
{ "ok": true, "repo": "alpha", "target": { "ref": "main", "commit": "" }, "mrs": [] }
```

Errors: `500` when the index cannot be read.

### `GET /api/repos/{name}/branches/{id}/graph`

Anyone signed in. The graph file of the entry of the index whose `id` is `{id}`, as it is stored (the format of `graph-format.md`), `application/json`. Errors: `404 no such branch` (not in the index), `404 no such graph` (file missing), `500` (file unreadable). The kept comparisons and the layout files an older sync wrote are never reachable here.

### `GET /api/repos/{name}/project/graph`

Anyone signed in. The graph of the target branch's tip (`project.json`), nothing compared. Errors: `404 no graph of the project`.

## Compare

### `GET /api/repos/{name}/compare?base=<ref>&head=<ref>`

Anyone signed in. The graph that compares `head` with `base` in the repository's mirror, in the format of a branch graph. A ref is a branch name (looked up among the branches and remote-tracking branches `shape sync` lists) or a commit id of 7 to 40 lower-case hex digits; both keys are needed, each once, and no other key. As for a synced branch, `head` is compared from its merge base with `base`: in the graph `head.ref` is the full id of the head commit and `base.ref` the full id of the merge base.

The graph is kept in the repository's data folder under `compare/`, named after the two commit ids, and read from there when asked again (`30` are kept per repository, the oldest beyond are removed). One comparison is computed at a time, the others wait their turn, and requests for the same one share it. The request waits at most 120 s: past that, the comparison carries on and is kept when it ends, so that asking again gets it.

Errors:

| status | when |
|---|---|
| `400` | a ref missing, given twice, badly encoded, or not a branch name or commit id (`base is not a branch name or a commit id of 7 to 40 hex digits`), or another key (`the only query keys are base and head`) |
| `404` | `no such repository`, or `base names no branch or commit of this repository` (or `head`) |
| `409` | `this repository has not been synced yet: there is nothing to compare` |
| `422` | `base and head share no history` |
| `500` | `the comparison failed`, `the comparison could not be prepared` (the cause goes to the error output) |
| `504` | `the comparison is still being computed: ask again in a moment` |

## Review marks

### `GET /api/repos/{name}/review`

Anyone signed in. The reader's marks and notes of the repository: one JSON object the page defines, keyed by the merge request's `id` (the service stores it whole and reads none of it). With sign-in, each account has its own, and one without its own state yet gets the shared one; without sign-in it is the shared one. `{}` when there is none.

```json
{ "epic-8": { "reviewed": "ddf00a3c...", "note": "Seed looks fine.", "at": "2026-12-04T13:40:00.000Z" } }
```

### `PUT /api/repos/{name}/review`

Anyone signed in (it changes the caller's own state). Body: the state, a JSON object of at most 1 MiB. It replaces the whole state; of two written together, one wins whole. Answer: `204`, no body.

Errors: `404 this repository has not been synced yet` (nothing to review before its first sync), `400 refused: the body holds a NUL character` (the database cannot store one), the body errors of "What every request goes through", `413` above 1 MiB.

## Platforms and tokens

A platform as the answers show it:

```json
{ "name": "work", "kind": "gitlab", "host": "gitlab.example.com:8443", "cli": true,
  "tokenSet": true, "cliInstalled": false }
```

`host` is the effective host (`null` for `git`). `tokenSet` says whether a token is stored; `tokenReadable: false` is added when one is stored but cannot be opened with the service's key (the key file was lost: set the token again). `cliInstalled` is in the list and in the token answers only. The token itself is never in any answer, error or log.

### `GET /api/platforms`

Admin. `{"ok":true,"platforms":[P, ...]}`.

### `POST /api/platforms`

Admin. Adds a platform, or with `replace` replaces the one of the same name. Body (at most 16 KiB): `name` and `kind` (`github`, `gitlab` or `git`) are needed; `host` (`name` or `name:port`, not for `git`), `cli` (default true) and `replace` (default false) are optional. A replacement of another kind or host removes the stored token. Answer: `{"ok":true,"platform":P,"tokenCleared":false}` (P without `cliInstalled`). Errors: `400` (`there is already a platform called `work``, a field refused, `a git platform has no host and no token`; `tokenEnv` is an unknown field), `409` while a sync runs.

### `DELETE /api/platforms/{name}`

Admin. Removes a platform that no repository names, and its token. Answer: `{"ok":true,"platform":P}`. Errors: `404 there is no platform called `nope``, `400 the platform `work` is used by alpha; change or remove them first`, `409` while a sync runs.

### `PUT /api/platforms/{name}/token`

Admin. Body `{"token": "..."}` (at most 16 KiB). The whitespace around the token is taken off; it must be 1 to 4096 bytes of printable ASCII without spaces. It is sealed at once with the key `<home>/secret.key` and stored; it is never returned. Answer: `{"ok":true,"platform":P}` with `tokenSet` true. Errors: `404 there is no platform called `nope``, `400` (`the token is empty`, `the token is longer than 4096 bytes`, `the token holds a space, a control character or a character that is not ASCII`, `a git platform has no API: it takes no token`, `unknown field: x`), `409` while a sync runs. No refusal repeats the token.

### `DELETE /api/platforms/{name}/token`

Admin. Removes the stored token (also fine when there was none). Answer: `{"ok":true,"platform":P}` with `tokenSet` false. Errors: `404` for an unknown platform, `409` while a sync runs.

## Sync

A sync runs in the service, one at a time, in a thread of its own; its lines are kept in memory so that anyone can follow it from the start. The lock is also held in the database, so a sync started from a terminal (`shape sync`) is seen too, and settings changes are refused while either runs.

### `POST /api/sync`

Admin. Starts a sync. Body (at most 16 KiB): `{"names": ["alpha"]}`, at most 64 repository names; without `names` (or `{}`) every enabled repository. Answer: `202 {"ok":true}` at once. Errors: `400` (`names is a list of repository names`, a name that is not valid, `unknown field: repos`), `409 a sync is already running`. A name that is not a repository is not refused here: it shows in the events.

### `GET /api/sync/events`

Admin. The lines of the running or last sync so far, then the new ones as they come, until the last one. `Content-Type: application/x-ndjson`, sent in chunks as they are written, one JSON object per line. Since the service started, with no sync yet, the only line is `{"event":"idle"}`. A page opened during a sync follows it from its first line.

```
{"event":"start","repos":["alpha"]}
{"event":"step","repo":"alpha","step":"fetch"}
{"event":"step","repo":"alpha","step":"list"}
{"event":"step","repo":"alpha","step":"build","total":1}
{"event":"mr","repo":"alpha","outcome":"built","name":"fix","detail":"1 ahead, classes +0 ~1 -0, links +0 -0, entry points 1/1"}
{"event":"step","repo":"alpha","step":"project"}
{"event":"done","name":"alpha","outcome":"ok","open":1,"...":"..."}
{"event":"end","ok":1,"failed":0}
{"event":"exit","code":0}
```

The events are those `shape sync --json` prints, described in `repositories.md` (`start`, `step`, `mr`, `note`, `done`, `end`). The last line is always `{"event":"exit","code":n}`: `n` is 1 when the sync was refused or every repository failed, and the line has an `error` when shape stopped without saying why. A refusal before the first repository (an unknown name) is `{"error":"there is no repository called `nope`","ok":false}` then the exit line with code 1. At most 16 followers at once.

## Limits

| what | limit |
|---|---|
| body of the settings, platforms, tokens, sign-in settings, sync | 16 KiB |
| body of the review state | 1 MiB |
| a source | 2048 bytes |
| names in a sync | 64 |
| a token | 4096 bytes |
| comparisons kept per repository | 30 |
| a request's wait for a comparison | 120 s |
| requests answered at once / followers of the sync | 64 / 16 |
| sessions and pending sign-ins in memory | 2000 each, the oldest go first |

- There is no overall time limit on a sync: each step has its own (a fetch 600 s by default, a platform call 30 s to 120 s), a sync of many repositories can run for a long time.
- A slow client is only partly bounded: the service reads a request as it comes and has no limit on how long a client takes to send one. Serving the internet needs a reverse proxy in front that does.
- Sessions are in memory: one service, and a restart signs everybody out.
- Sign-in requests are not rate limited: a flood of `/auth/login` can fill the table of pending sign-ins (2000 entries) and push out real ones. `/auth/logout` is a `GET`: it refuses a request the browser marks cross-site (`Sec-Fetch-Site`), but a browser that sends no such header can be signed out by another site.
