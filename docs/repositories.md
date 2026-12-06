# Repositories and platforms

`shape` can follow several repositories, each on its own platform (GitHub, GitLab, or plain git). It keeps its own copy of each one, reads its open merge requests from the platform, builds their graphs (the format in `graph-format.md`, listed by an `index.json` described in `mr-index.md`), and keeps how each last sync went, the list a page starts from. The settings and that list are in `shape`'s own PostgreSQL database; the mirrors and graphs are files in the home folder. `shape serve` serves it all (`api.md`).

```
shape platform add|list|remove|token ...   the platforms and their tokens
shape repo add|set|list|remove|enable|disable ...   the repositories
shape sync [<repo>...]                  fetch, read merge requests, build, project graph
shape serve                             the page and the API (api.md)
```

Every command takes `--home <folder>` and `--database-url <url>` (else `SHAPE_HOME`, `SHAPE_DATABASE_URL`); `platform`, `repo` and `sync` also `--json`. The database is needed by `serve`, `platform`, `repo` and `sync`: without one they stop with `no database: set SHAPE_DATABASE_URL or --database-url`. The database URL holds a password, so prefer the variable to the option, which other users of the computer can see.

## The home folder

Everything the program keeps as files lives in one folder, the **home**: `--home <folder>`, else the environment variable `SHAPE_HOME`, else the current folder.

```
<home>/
  secret.key                 the key that seals the platform tokens, made the first time one is stored (never put it in git)
  repos/<name>.git           the tool's bare mirror of each repository (git-ignored)
  viewer/data/<name>/        one repository's index.json, graphs <id>.json, project.json, compare/ (kept comparisons)
```

The rest is in the database: the platforms and repositories, the sealed tokens, the last result of each sync, the reader's review marks, and the sign-in settings and accounts. At the first start of `serve`, `platform`, `repo` or `sync` with a database that holds no platform and no repository, and a `shape.toml` in the home folder, the old files are imported once (see "shape.toml").

`viewer/data/btlr-mrs/` (from `shape mrs`) is left as it is; `shape sync` writes beside it, never into it, and the service does not serve it. The role tables (`data/*.toml`) are built into the program, so it finds them from any folder; `--roles`, `--class-roles`, `--member-kinds` and `--java-libraries` of `shape mrs`, `diff` and `snapshot` override them by file. `shape sync` and the service always use the built-in ones.

## shape.toml

The settings are in the database. `shape.toml` is only an **import source**: the file the settings were kept in before. When `shape serve`, `shape platform`, `shape repo` or `shape sync` starts, the database holds no platform and no repository, and `<home>/shape.toml` exists, it is read once with `viewer/data/repos.json`, `auth.json` and the review files (`review.json`, `review.<account id>.json`), written into the database in one transaction, and each file read is renamed with `.imported`. One line on the error output says what came in. Once the database holds settings the files are left alone. The commands below change the database, never this file. It looks like this:

```toml
# shape settings: platforms and repositories to follow.

[[platform]]
name = "work"                       # lower-case letters, digits, - and _
kind = "gitlab"                     # github | gitlab | git
host = "gitlab.example.com:8443"    # default: github.com / gitlab.com; none for git
cli = true                          # use gh / glab when installed (default true)

[[repo]]
name = "btlr"                       # mirror repos/btlr.git, data viewer/data/btlr/
source = 'C:\Users\Ann\git\btlr'    # a local clone (only fetched from) or a clone URL
platform = "work"                   # optional: found from the URL's host
project = "team/back/btlr"          # optional: found from the URL's path
target = "main"                     # optional: the source's default branch
lang = "java"                       # optional: java | rust | typescript; default every language found
branches = true                     # also list unmerged branches without a merge request (default true)
enabled = true                      # synced by `shape sync` without names (default true)
```

It is checked when imported; a bad entry stops the import, naming it, and nothing is written.

- **Names** (platform and repository): 1 to 64 characters, lower-case letters, digits, `-`, `_`, starting with a letter or digit, not a Windows device name (`con`, `nul`, `com1`...).
- **source**: `ssh://[user@]host[:port]/path`, `user@host:path` (`git@github.com:o/r.git`), `https://host[:port]/path`, or the absolute path of an existing folder. Refused: anything starting with `-`, holding control characters, using another transport (`ext::`, `fd::`, `file://`, `git://`, `http://`, any `<helper>::<address>`), or a relative path (the commands make an existing relative folder absolute). A password or token in an https URL works for git but is never shown: the sync result and `--json` output strip it.
- **project**: `owner/name` or `group/subgroup/.../name`; each part letters, digits, `.`, `_`, `-`, not starting with `.` or `-`.
- **target**: a branch name git accepts that cannot be read as an option.
- **token_env** (old files only): the environment variable a platform's token used to be read from. It is not imported and the variable is never read: type the token again (see "Tokens"). The import line names each platform that had one.

### What is worked out when left out

- **Platform**: the one named; else, from the source URL's host (for a local clone, the URL of its `origin` remote), the listed platform with that host (port ignored); else, for `github.com` or `gitlab.com`, a built-in one (`name` is the host, `cli = true`, no token); else none: plain git.
- **Project**: the path of that URL without `.git` (`git@github.com:D3lt4lph4/btlr.git` gives `D3lt4lph4/btlr`).
- **Target**: for a URL, the branch the remote's `HEAD` points to; for a local clone, the branch its `origin/HEAD` points to, else `main`, else `master`, else its checked-out branch. It is read again at every sync. A name that is not a branch of the mirror is looked up as `origin/<name>` (local clones bring their remote-tracking branches).

## Commands

All of them print plain lines, or with `--json` one JSON object: `{"ok": true, ...}`, or `{"ok": false, "error": "<one line>"}` with exit code 1. A change is made in the database, so a page lists the repositories as they now are. The API makes the same changes and answers with the same JSON (`api.md`).

### Platforms

```
shape platform add <name> --kind github|gitlab|git [--host <host[:port]>] [--no-cli] [--replace] [--json]
shape platform list [--json]
shape platform remove <name> [--json]
shape platform token <name> [--clear] [--json]
```

- `add` refuses a name already taken unless `--replace`. A replacement of another kind or host removes the stored token (`tokenCleared` in the JSON says so). `remove` refuses a platform a repository names, and removes the platform's token.
- `token` reads the token from standard input, one line, never from an argument; with `--clear` it removes the stored token instead.
- A platform as JSON (`add`, `remove`, `token`: `{"ok": true, "platform": P}`, `add` also with `"tokenCleared"`; `list`: `{"ok": true, "platforms": [P, ...]}`):

```json
{ "name": "work", "kind": "gitlab", "host": "gitlab.example.com:8443", "cli": true,
  "tokenSet": true, "cliInstalled": false }
```

  `host` is the effective host (the default one when none is set; `null` for `git`). `tokenSet` says whether a token is stored; `"tokenReadable": false` is added when one is stored but cannot be opened with the key at hand (see "Tokens"). `cliInstalled` (`gh --version` or `glab --version` runs) is in `list` and `token` only. The token itself is never read out.

### Tokens

A token is typed once: in the page's settings, with `PUT /api/platforms/<name>/token`, or with `shape platform token <name>` (standard input; the command line never takes it, since arguments are seen by every user of the computer). It is 1 to 4096 bytes of printable ASCII without spaces, the whitespace around it is dropped. It is sealed at once with XChaCha20-Poly1305 under the key `<home>/secret.key` (32 random bytes, made the first time a token is stored or `shape serve` starts, never replaced) and stored in the database; it is bound to the platform's name, so a sealed value moved to another platform does not open. It is never returned, printed or put in a log or an error. `shape sync` opens it with the key of the home folder (the service with its own, the same file), and never makes a key.

What this does not do:

- Whoever can read both the home folder (the key) and the database (the sealed tokens) can read the tokens.
- There is no key rotation.
- Losing `secret.key` makes the stored tokens unreadable: `shape serve` then makes a new key at its next start and warns, naming the platforms; their tokens are shown as unreadable (`tokenReadable: false`), `shape sync` reports a note and goes on without them, and they are typed again. Putting the old file back opens them again.
- The database password (`SHAPE_DATABASE_URL`) and the OIDC client secret still come from the environment.

### Repositories

```
shape repo add <name> --source <url|path> [--platform <name>] [--project <path>] [--target <branch>] [--lang java|rust|typescript] [--branches true|false] [--disabled] [--json]
shape repo set <name> [--source ...] [--platform ...] [--project ...] [--target ...] [--lang ...] [--branches true|false] [--clear platform|project|target|lang]... [--json]
shape repo list [--json]
shape repo remove <name> [--purge] [--json]
shape repo enable <name> [--json]
shape repo disable <name> [--json]
```

- `add` needs `--source`; a local folder must exist. `set` changes only what is given; `--clear` (repeatable) goes back to the default of a field.
- `remove` keeps the mirror, the data folder and the reader's review marks unless `--purge`, which deletes exactly `repos/<name>.git`, `viewer/data/<name>/` and the marks of that repository in the database.
- A repository as JSON (`add`, `set`, `enable`, `disable`: `{"ok": true, "repo": R}`; `remove`: `{"ok": true, "repo": R, "removed": ["<paths deleted by --purge>"]}`; `list`: `{"ok": true, "home": "<absolute home>", "repos": [R, ...]}`):

```json
{
  "name": "btlr",
  "source": "C:\\Users\\Ann\\git\\btlr",
  "sourceKind": "path",
  "platform": null, "project": null, "target": null, "lang": null,
  "branches": true, "enabled": true,
  "resolved": {
    "platform": { "name": "github.com", "kind": "github", "host": "github.com" },
    "platformInferred": true,
    "project": "D3lt4lph4/btlr"
  },
  "mirror": "repos/btlr.git", "mirrorExists": true,
  "folder": "btlr"
}
```

  `platform` ... `enabled` are the settings as written (`null` when left out); `resolved` is what sync will use (`resolved.platform` is `null` for plain git). `source` has any password stripped. `folder` is relative to `viewer/data/`.

### shape sync

```
shape sync [<name>...] [--json] [--timeout <seconds>]
```

Syncs the repositories named, or every enabled one. For each, in the order of the settings:

1. **fetch**: creates `repos/<name>.git` (bare) on first use, then fetches into it, with `--prune` so that deleted branches go: every branch (`refs/heads/*`); from a local clone also its remote-tracking branches (`refs/remotes/*`); and the platform's merge request heads, `refs/pull/*/head` (GitHub) or `refs/merge-requests/*/head` (GitLab), both from a local clone. A local clone is only read: git fetches *from* it into the mirror.
2. **list**: reads the open merge requests from the platform (see "Platforms").
3. **build**: builds each merge request's graph into `viewer/data/<name>/`, reusing those whose two commits did not move, as `shape mrs` does (see "Rebuilding" in `mr-index.md`), and writes `index.json`.
4. **project**: builds the graph of the target's tip alone (`base` is `null`, see `graph-format.md`), with the same languages and tables as the merge requests, into `viewer/data/<name>/project.json`, so that a page can show the project as it is on the target with nothing compared. It is reused, not rebuilt, when the old index's `project.commit` is the target's tip, the file is still there, and the old index's `version`, `graphVersion` and `lang` are those of this run. When it cannot be built, a `note` says why, the index has no `project`, and the sync carries on.

There is no layout step: the page lays out its maps in the browser (see "The page"), and the map layouts older versions wrote beside the graphs (`*.layout.json`) are deleted during the build. Only one sync runs at a time, here or in the service: another is refused with `a sync is already running`. After each repository the sync writes its result to the database (see "The last sync result"). One repository failing (fetch refused, source gone, no such target...) never stops the others. The exit code is 1 only when every repository synced failed (or the settings cannot be read).

`--timeout` limits one fetch (default 600 s; reading a default branch or an origin URL has 30 s, a platform's CLI 120 s, each `curl` request 30 s). Nothing limits a whole sync. git runs without a shell and can never stop to ask: `GIT_TERMINAL_PROMPT=0`, `GCM_INTERACTIVE=never`, `credential.interactive=never`, `GIT_SSH_COMMAND="ssh -oBatchMode=yes -oConnectTimeout=20"` unless the machine sets its own, `protocol.ext.allow=never`, `protocol.fd.allow=never`, and every value after `--`. Access is whatever git already has (ssh key in an agent or without passphrase, credential helper); a missing key fails with git's one line, such as `git@github.com: Permission denied (publickey).`

Plain output, one line per step and per merge request:

```
syncing btlr, code-review
btlr: fetch
btlr: list
btlr: build 4
  built   epic-8  3 ahead, classes +0 ~5 -0, links +0 -0, entry points 6/208
btlr: project
btlr: note: no merge request titles: gh: not installed; no token set (set the platform's token to read its API)
btlr: ok, 4 open (0 merge requests, 4 branches), 4 changed, 0 failed, 68.7 s
code-review: failed: fetch failed: the source folder F:\x does not exist
1 synced, 1 failed
```

With `--json`, one JSON object per line, each with an `event`:

| event | fields |
|---|---|
| `start` | `repos`: the names about to be synced |
| `step` | `repo`, `step`: `fetch`, `list`, `build` or `project`; `build` also has `total`, the merge requests about to be built or reused (one `mr` event `built`, `reused` or `failed` follows for each) |
| `mr` | `repo`, `outcome` (`built`, `reused`, `removed`, `failed`, `note`), `name` (the branch, or `#7` / `!12` for a merge request whose head could not be found), `detail` |
| `note` | `repo`, `message` (why there are no merge request titles or no project graph, or that a stored token cannot be read) |
| `done` | the repository's last sync result (below), flattened: `{"event": "done", "name": "btlr", "outcome": "ok", ...}` |
| `end` | `ok`, `failed`: how many repositories |

An error before the first repository (unreadable settings, an unknown name, another sync running) prints `{"ok": false, "error": "..."}` and exits with 1.

## Platforms: how merge requests are read

| kind | first | then |
|---|---|---|
| `github` | `gh api --hostname <host> --paginate -- repos/<owner>/<name>/pulls?state=open&per_page=100` when `cli` is true and `gh` is installed | with a stored token: `curl` to `https://api.github.com/repos/<owner>/<name>/pulls?state=open&per_page=100&page=N` (GitHub Enterprise: `https://<host>/api/v3/...`), header `Authorization: Bearer <token>` |
| `gitlab` | `glab api --hostname <host> --paginate -- projects/<url-encoded path>/merge_requests?state=opened&per_page=100` | with a stored token: `curl` to `https://<host>/api/v4/projects/<url-encoded path>/merge_requests?state=opened&per_page=100&page=N`, header `PRIVATE-TOKEN: <token>` |
| `git` | nothing: the unmerged branches | |

- `gh` and `glab` keep their own sign-in (`gh auth login`, `glab auth login`, once); they run with prompts disabled.
- **The token** is opened from the database at sync time (see "Tokens") and written, with the URL, to `curl`'s standard input as a config file (`curl --config -`), so it is never on a command line, in a URL, in an argument list or in a log. A token holding a line break or another control character is refused. curl runs with `--proto =https`, no redirects, `--max-time 30`. Pages are read until one holds fewer than 100 (at most 100 pages). An answer that is not 2xx is an error line with its status and the API's `message` (`HTTP 401: Bad credentials`).
- When the CLI fails or is missing, the token is tried; when neither works, the repository is synced as plain git, and the reason is kept (`index.json` `platform.note`, the result's `note`): `gh: not installed; no token set (set the platform's token to read its API)`, `token: HTTP 401: Bad credentials`... A stored token that cannot be opened is a `note` event of the sync, and the repository is read without it.

Fields read (GitHub / GitLab): `number` / `iid` as `number`; `title`; `html_url` / `web_url` as `url`; `state` (GitLab's `opened` is written `open`); `draft` / `draft` or `work_in_progress`; `head.ref` / `source_branch` as the head branch; `base.ref` / `target_branch` as the branch it merges into; `user.login` / `author.name` as `openedBy`; `updated_at` as `updatedAt`. A merge request is **from a fork** when its head repository differs from its base one (`head.repo.full_name`, or `source_project_id` against `target_project_id`).

### What the list holds

With the platform read:

- every **open merge request** (`kind: "mr"`, id `mr-<number>`), compared from the merge base of its head with **its own target branch** (`baseRef`), not the repository's target. When that branch is not in the mirror, it is compared with the repository's target after a `note`;
- its head is the platform's own ref, `refs/pull/<n>/head` or `refs/merge-requests/<iid>/head`, when it was fetched (exactly what the platform shows, also for a fork), else its branch (`refs/heads/<branch>`, then `refs/remotes/origin/<branch>`). A fork's merge request whose platform ref is not there is reported `failed` and left out (a local-clone source rarely holds those refs);
- then, when the repository's `branches` is true (the default), every **unmerged branch without a merge request** (`kind: "branch"`, id from the branch name as in `mr-index.md`): a branch counts as having one when it is the head branch of a merge request of the same project or points at the same commit as a merge request's head. Branches are listed because work often sits on a pushed branch before anyone opens a merge request; a page should show them quieter, below the merge requests. Set `branches = false` for a repository with many stale branches.

Without it (plain git, no access, or the API failed), the list is every unmerged branch exactly as `shape mrs` makes it, each with `kind: "branch"`.

## index.json additions

`shape sync` writes the index of `mr-index.md` (version 4; the additions are optional fields, and `shape mrs` writes none of them) with:

```json
{
  "repo": "btlr",
  "platform": { "kind": "github", "host": "github.com", "project": "D3lt4lph4/btlr", "via": "gh", "note": null },
  "project": {
    "graph": "project.json",
    "commit": "fff906dcda5e3f84a80bf3d16ee5aa38a58bdc84",
    "date": "2026-12-01T18:02:11+01:00",
    "summary": { "modules": 9, "classes": 177, "links": 427, "entryPoints": 208, "libraries": 15 },
    "projects": [
      { "id": "backend", "path": "backend", "lang": "java", "modules": 7, "classes": 142, "entryPoints": 151 },
      { "id": "frontend", "path": "frontend", "lang": "typescript", "modules": 2, "classes": 35, "entryPoints": 57 }
    ]
  },
  "mrs": [
    { "id": "mr-2", "kind": "mr", "branch": "epic-8-phase-B", "number": 2, "title": "...", "url": "...", "state": "open",
      "baseRef": "main", "headRef": "refs/pull/2/head", "openedBy": "ann", "updatedAt": "2026-12-01T10:00:00Z", "...": "..." },
    { "id": "old-fix", "kind": "branch", "branch": "old-fix", "...": "..." }
  ]
}
```

- `repo` is the repository's name in the settings (and so is `repo` in each graph file).
- `platform.kind`: `github`, `gitlab` or `git`; `host` and `project` when there is a platform; `via`: `gh`, `glab`, `token`, `file` (tests) or `git` (the unmerged branches); `note` (left out when empty): why not read from the platform.
- `project`: the project graph of the target branch (step 4 above); left out when it could not be built. `graph` is the file, relative to the index; `commit` the full hash of the target's tip and `date` its committer date (ISO 8601 with offset, as for merge requests). In `summary` and per project: `modules` are the modules that hold at least one class (see "Modules" in `graph-format.md`: the packages right below the root of a language's tree, with a module that holds most of its project counted as its parts), and for a project those that hold one of its classes; `classes` the class nodes; `links` the `depends` links between classes; `entryPoints` the entry points, counted as `summary.entryPoints.total` of a merge request (see `mr-index.md`); `libraries` the library nodes. `projects` lists the projects of the graph (see "Projects" in `graph-format.md`), sorted by `id`.
- per entry: `kind` (`mr` or `branch`), `headRef` (only when the head came from the platform's ref), `openedBy` and `updatedAt` (merge requests only). `title`, `url`, `state`, `number`, `draft`, `baseRef` are as in `mr-index.md`. For a merge request, `branch` is its head branch name (the fork's branch name for a fork).

## The last sync result

Kept in the database, one per repository, written by `shape sync` after each repository; a repository never synced has an empty one. `GET /api/repos` lists them, in the order of the settings (`api.md`), and the `done` event of a sync is one. Before the database it was the file `viewer/data/repos.json`, `{"version": 1, "updated": ..., "repos": [...]}`, which is imported once and renamed `repos.json.imported`. A result:

```json
{
  "name": "btlr",
  "enabled": true,
  "platform": { "name": "github.com", "kind": "github", "host": "github.com" },
  "project": "D3lt4lph4/btlr",
  "source": "C:\\Users\\Ann\\git\\btlr",
  "sourceKind": "path",
  "target": "main",
  "folder": "btlr",
  "lastSync": "2026-12-04T20:13:15Z",
  "lastOk": "2026-12-04T20:13:15Z",
  "outcome": "ok",
  "error": null,
  "via": "git",
  "note": "gh: not installed; no token set (set the platform's token to read its API)",
  "open": 4, "mrs": 0, "branches": 4, "changed": 4, "failed": 0,
  "classes": 177, "modules": 9,
  "seconds": 68.7
}
```

| field | meaning |
|---|---|
| `name`, `enabled` | from the settings |
| `platform` | the platform used at the last sync (`name` is the host for the built-in github.com / gitlab.com), `null` for plain git or never synced |
| `project`, `target` | as used at the last sync |
| `source`, `sourceKind` | the source with any password stripped; `url` or `path` |
| `folder` | the folder of its `index.json` below `viewer/data/` (its name) |
| `lastSync`, `lastOk` | UTC times of the last sync tried and the last one that went well; `null` when never |
| `outcome`, `error` | `ok` or `failed` (`null` when never synced), and the one line why |
| `via`, `note` | how the merge requests were read, and why not from the platform (as in `index.json`) |
| `open` | entries in its index; `mrs` of them merge requests, `branches` unmerged branches |
| `changed` | entries new or moved (another base or head) since the sync before; every entry on a first sync; 0 after a failed sync |
| `failed` | merge requests that could not be built in the last sync (left out of the index, tried again next time) |
| `classes`, `modules` | from the `summary` of the index's `project`; left out when unknown (never synced, or no project graph) |
| `seconds` | how long the last sync took |

After a failed sync the counts stay those of the last index that was written, which is still in its folder.

## The page

`mockups/review-app.html` (served by `shape serve`, built into the program) opens on the enabled repositories of `GET /api/repos`: one each (a card on a computer, a row on a phone) with its name, its platform and project (or `git`), what is open (merge requests, then unmerged branches), how many changed at the last sync, when it was synced, the size of the project on its target branch, and its error when that sync failed. With a single enabled repository it opens straight on its merge requests. A repository's page starts with the project on its target branch, then lists every branch that is not merged into it, newest first, by branch name. A branch with an open merge request carries it on its row, as `!12` (GitLab) or `#12` (GitHub) and its title; inside the branch, the panel under its name gives the merge request's state, who opened it and a link to it, or says that there is none (or why merge requests could not be read).

One bar is always there, across the top on a computer (900 px and wider) and along the bottom on a phone: the branches and the project of the repository last opened, the documentation, the settings, and on a computer the repository switch, the account and Sign out.

```
#repos                   the repositories
#repo=<name>             its merge requests
#repo=<name>&mr=<id>     one merge request (a reload comes back to it)
#repo=<name>&project     the project on its target branch: nothing compared, nothing coloured
#mr=<id>, #project       the same, in the first repository
#docs[=java|rust|typescript]   how each language is read, and what to write so that it is read well
#settings[=signin]       the settings (admins only)
```

**The project on the target branch** is `project.json` (see "index.json additions"), shown with the same tabs as a merge request, the first one being an overview instead of the findings: its numbers, what to watch (the graph's findings), the heaviest methods, the largest modules, and the libraries that do the same job.

**One project at a time.** When a graph holds several projects (`projects` in `graph-format.md`: a back end and a front end, several crates), a strip under the bar picks one, and the tabs, the map and the exports show that one only. A merge request opens on the project it changes most; the choice is then remembered per repository in the browser. Links from one project to another, such as a front end's requests to the back end, are not drawn; the request's verb and path still show on its step. `mockups/graph-split.js` is that cut, used by the page and by its layout worker, which lays out one map per project.

**Export.** The arrow in the bar inside a merge request or a project saves what is shown as a file: the graph (JSON), the map as a picture (SVG or PNG), the modules and their links as Mermaid text, a Markdown summary, or the whole page with that graph and its layout inlined (HTML: one file that opens without the server, to send to someone). Everything is made in the browser.

**The map's layout** is worked out in the browser, by a Web Worker (`/layout-worker.js`, built into the program), the first time a graph's map is opened, and kept in the browser's IndexedDB for the same commits. The sync writes no layout files.

**Inheritance on the map.** When a class of one module implements or extends a class of another, the arrow between the two modules is dashed with a hollow head, as in a class diagram, and its panel says how many of its links are inheritance. A main class says what it implements under its name, and a contract how many classes implement it.

On a screen 1100 px wide or more the findings (or the overview) stay on the left and the other tabs are beside them.

### Settings, through the API

`shape serve` answers the page's calls under `/api/` (all of them in `api.md`), and the page shows a settings control to admins only: when sign-in is off everybody is one. The settings screen has two tabs. **Repositories** adds, edits, enables, disables and removes repositories (removing asks again in the page, with a separate choice for `--purge`), adds and removes platforms (showing whether the CLI is installed and whether a token is set), types or removes a platform's token, and syncs one repository or all with the progress of each. **Sign-in** shows the provider in force and who has signed in, and changes its address, client, admin role and session length (see `docker.md`).

Each call makes the same change as the command of the same name and answers with the same JSON, so a refusal reads as the command's would, minus mentions of options of the command line:

| the page | the API | the command |
|---|---|---|
| add, edit, enable, disable, remove a repository | `POST /api/repos`, `PATCH` and `DELETE /api/repos/<name>` (`enabled` is a field of `PATCH`) | `repo add`, `set`, `enable`, `disable`, `remove` |
| add, remove a platform | `POST /api/platforms`, `DELETE /api/platforms/<name>` | `platform add`, `remove` |
| type, remove a token | `PUT`, `DELETE /api/platforms/<name>/token` | `platform token` |
| sync | `POST /api/sync`, then `GET /api/sync/events` | `sync --json` |

- Every field is checked (names, source forms, project, branch, host), and unknown fields are refused. A token goes in and never comes out.
- A request must be addressed to the service's own host name (DNS rebinding); a write must come from the page itself (`Origin`, `Sec-Fetch-Site`), as `application/json`, at most 16 KB; settings changes are refused while a sync runs, here or in another program.
- The service runs one sync at a time and keeps its events, so a page opened or reloaded during a sync follows it. A sync started from a terminal is seen too (the lock is in the database), though its events are not.

### The page as one file

`shape sync` builds no standalone pages, and the scripts that did (`build-standalone.py`) are gone. Inside a merge request or a project, the export menu's "Whole page · HTML" saves one file: the page with that graph and its map's layout inlined. It makes no request at all, keeps review marks in the browser, and has no settings.

## Limits

- One sync at a time per database: two at once could both write the same mirror and result. The lock is held in the database, so the service and `shape sync` see each other; a second one is refused.
- GitLab is checked with fixtures only (no GitLab repository or token on the machine where this was written), and so is the GitHub token route and `gh api`.
- A self-hosted platform must speak https with a certificate curl trusts; plain http is refused.
- Removing a repository from the settings leaves its folder in `viewer/data/` until `repo remove --purge`.
