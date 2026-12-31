# Merge request index (version 4)

`shape mrs` compares every branch not yet merged into a target branch with it, and writes one graph file per branch (the format in `graph-format.md`) and an `index.json` that lists them. The review page reads the index to show the list of merge requests, and opens a graph when one is chosen.

```
shape mrs --repo <path> [--target <branch>] --out-dir <folder> [--no-github] [--lang java|rust|typescript] [--source changed|all|none] [--roles ...] [--class-roles ...] [--member-kinds ...]
```

`shape sync` writes the same index for each repository it follows, with a few more fields (the platform, the kind of each entry: merge request or branch, and the project graph of the target branch); see `repositories.md`.

- `--no-github` skips reading the repository's pull requests (see "Pull requests").
- `--source` says which methods carry their lines in the graphs (`source` in `graph-format.md`): those the branch adds, changes or removes (the default), every method, or none.

- `--target` is the branch the others would be merged into. Left out, it is the branch `origin/HEAD` points to, else `main`. A name that is not a local branch is looked up as `origin/<name>`.
- The languages are found from the files at the target's tip unless `--lang` is given (every language with source files, see "Several languages" in `graph-format.md`), and the same languages are used for every branch.
- The repository is only read: nothing is fetched, checked out or written in it. Remote-tracking branches are as fresh as the last fetch someone else made.

## What counts as a merge request

A merge request, at this stage, is a branch with commits the target does not have:

- local branches and remote-tracking branches (`origin/x`) are both read;
- the target itself is left out, locally and on any remote, and so are symbolic refs such as `origin/HEAD`;
- a remote-tracking branch whose local branch of the same name points at the same commit is left out (the short name is kept); when the two point at different commits, both are listed;
- a branch the target already contains (no commit ahead) is left out, and so is one that shares no history with it.

Each merge request is compared from the **merge base** of the target and the branch to the branch tip, not from the target's tip: work merged into the target after the branch started does not show up as removed by the branch. In its graph file, `head.ref` is the branch name and `base.ref` is `merge-base <target>`. A merge request with an open pull request is compared with the pull request's base branch instead (see "Pull requests").

## index.json

```json
{
  "version": 4,
  "repo": "btlr",
  "lang": "java+typescript",
  "graphVersion": 4,
  "source": "changed",
  "target": { "ref": "main", "commit": "fff906dcda5e3f84a80bf3d16ee5aa38a58bdc84" },
  "mrs": [
    {
      "id": "epic-8-phase-4-frontend",
      "branch": "epic-8-phase-4-frontend",
      "graph": "epic-8-phase-4-frontend.json",
      "base": "fff906dcda5e3f84a80bf3d16ee5aa38a58bdc84",
      "head": "7edacbfe3eed9dcf79abdc052968ba9649e3091a",
      "subject": "fix(auth): emit org attributes in token",
      "author": "Ann Smith",
      "date": "2026-07-19T20:45:04+02:00",
      "ahead": 23,
      "summary": {
        "classes": { "added": 17, "changed": 28, "removed": 0 },
        "links": { "added": 59, "removed": 2 },
        "entryPoints": { "total": 53, "touched": 22 },
        "heavier": { "count": 6, "largest": { "class": "ActionService", "method": "execute", "before": 3, "after": 5 } },
        "heaviest": { "class": "McpToolsProvider", "method": "createWorkflowTool", "status": "changed",
                      "complexity": { "branches": 24, "nesting": 4, "loopDepth": 1 } },
        "findings": 9
      }
    }
  ]
}
```

- `version` is the version of this index format; `graphVersion` the version of the graph files it lists. `lang` names the languages read, joined with `+` in the order `java`, `rust`, `typescript` (`java`, `rust`, `java+typescript`). Graphs built for another set of languages are rebuilt, not reused. `source` is the `--source` the graphs were built with; an index without it was written before graphs carried any source and reads as `none`.
- `target.commit` is the full hash of the target's tip when the index was built.
- `mrs` lists the merge requests, newest head commit first (by committer date).

Each merge request:

| field | meaning |
|---|---|
| `id` | a name unique in the index and safe in a file name and a URL: the branch name with every character other than a letter, a digit, `.`, `_` or `-` turned into `-` (`feat/x` is `feat-x`). Names that would clash, also when case is ignored, or that are reserved (`index`, `review`, `project`), get `-` and eight hex digits of a hash of the branch name. |
| `branch` | the branch name as git shows it: `epic-8`, or `origin/epic-8` for a branch only seen on a remote |
| `graph` | the graph file, relative to the index: `<id>.json` |
| `base`, `head` | full hashes of the merge base and of the branch tip, the two sides the graph compares |
| `subject`, `author`, `date` | the first line of the head commit's message, its author name, and its committer date (ISO 8601 with offset) |
| `ahead` | commits on the branch that the target (or its pull request's base branch) does not have |
| `summary` | what the merge request changes, worked out from its graph (below) |
| `title`, `url`, `state`, `number`, `draft`, `baseRef` | optional, from the branch's open pull request (see "Pull requests"): its title (shown instead of the branch name), its link, its state (`open`), its number, `draft: true` for a draft, and the branch it would merge into, which the graph compares against |

### Summary

- `classes`: class nodes `added`, `changed` and `removed`.
- `links`: links between classes (`depends`) `added` and `removed`. Links to libraries are not counted.
- `entryPoints`: `total` is the number of entry points (methods of kind `endpoint`, leaving out a removed one that another method of the same name replaces). `touched` is how many of their call stacks the branch touches: the entry point or a method below it is added, changed or removed, or a call on the way is added or removed. It is the number of entry points whose `touched` is above 0, by the rule of "Call stacks" in `graph-format.md` (in `src/graph/stacks.rs`), the same numbers the Entry points page shows as "N changed".
- `heavier`: `count` is the number of `changed` methods that got more complex (more branches, else deeper nesting, else deeper loops, compared with `complexityBefore`). `largest` is the one whose branches rose the most, with `class`, `method`, and the branches `before` and `after`; `null` when none got heavier.
- `heaviest`: the most complex method among those the branch adds or changes (most branches, then nesting, then loop depth), with `class`, `method`, `status` and its `complexity`; `null` when none has a branch.
- `findings`: how many findings the graph lists (see "Findings" in `graph-format.md`).

Version 2 added `findings`, to the summary here and to the graphs; graphs listed by a version 1 index are rebuilt rather than reused, since they have no findings. Version 3 added `project` on class nodes and `projects` to the graphs (see "Projects" in `graph-format.md`); graphs listed by a version 2 index are rebuilt for the same reason. Version 4 added `module` to the class nodes (see "Modules" in `graph-format.md`), with the same effect.

`class` is the class name (for Rust, the type, or the module name for a free function), without its package.

## Rebuilding

Running `shape mrs` again on the same folder:

- reuses a merge request, without reading the code again, when the old index lists it under the same `id` with the same `base` and `head`, its graph file is still there, and the index's `version`, `graphVersion`, `lang` and `source` are those of this run (so a graph built without source is rebuilt when source is wanted). Its subject, author, date and `ahead` are read again from git. A graph built by an older `shape` with the same format version is reused as it is;
- removes the graph files of merge requests that are gone (only `<name>.json` files the old index listed; `index.json`, `review.json` and `project.json` are never removed);
- prints one line per merge request: `built`, `reused`, `removed`, or `failed` with the reason (a failed merge request is left out of the index and tried again next time), and a `note` before one that cannot be compared with its pull request's base branch.

## Pull requests

When the GitHub command-line tool `gh` is installed and signed in, `shape mrs` reads the open pull requests of the repository's `origin` (a `github.com` remote) and matches each merge request with the pull request whose head branch has its name (`epic-8`, also for `origin/epic-8`; the newest one when there are several). It runs, read-only, with the reviewed repository as working directory:

```
gh pr list --repo <owner>/<name> --state open --limit 500 --json number,title,url,state,isDraft,headRefName,baseRefName,author,updatedAt
```

`shape` has no HTTP client and no token of its own; `gh` does the talking. It prints one line first: `github: 3 open pull requests`, or `github: no pull requests read: <why>` (no `origin`, an `origin` elsewhere than GitHub, `gh` not installed, or `gh` failing, typically because it is not signed in), and then carries on as without it.

- A merge request with a pull request gets `title`, `url`, `state`, `number`, `draft` (only when true) and `baseRef`, and is compared with the pull request's base branch (the local branch of that name, else `origin/<name>`): from the merge base of that branch and the branch tip, with `ahead` counted against it, and `base.ref` in its graph `merge-base <base branch>`. When that branch is not known here or shares no history with the branch, the merge request is compared with the target as usual, after a `note` line saying why.
- When the pull requests were read, a merge request without one has none of these fields (its pull request was closed or merged). When they could not be read (or with `--no-github`), the fields are kept as the old index had them.

One-time setup on the computer that runs `shape mrs`:

```
winget install GitHub.cli
gh auth login
```

`gh auth login` asks for the GitHub account and stores its token with `gh`, not with `shape`. `--no-github` skips all of it.

## The page

`mockups/review-app.html` (built by `mockups/build-review-app.py` from `mr-list.html`, `settings.html`, `help.html`, `findings-list.html`, `call-stack.html` and `placed.html`, which also writes `mockups/layout-worker.js`) opens on the repositories (see "The page" in `repositories.md`), then on the list of merge requests of one; choosing one opens its tabs (below), with a thin bar on top to go to the previous or next one (the tab shown stays), back to the list, and to the merge request's details, reviewed mark and note.

- It is served by `shape serve` (http://localhost:8777/, see `api.md`) and reads only its endpoints: `GET /api/repos`, then `GET /api/repos/<name>/branches` (the `index.json` above) and the graphs it lists (`.../branches/<id>/graph`, `.../project/graph`). `#repo=<name>&mr=<id>` opens one merge request.
- The tabs are Findings, Entry points and Map, and Model when the repository states its model in `model.toml`. With a model written in TLA+ they are Findings, State (what is kept), Contract (how it is reached over HTTP), Rules (what must hold, and what covers each rule) and Entry points; Contract and Rules are left out when the graph has none. There is then no map: the sheet of an element of the model names the code that implements it. `?tab=` in the address opens a tab: `fd`, `state`, `contract`, `rules`, `md` (Model, or State in its place), `cs` (Entry points) or `om` (Map).
- The Map tab is the placed map. Its layout is worked out in the browser, by a Web Worker (`layout-worker.js`, which the service also serves), the first time a graph's map is opened, and kept in the browser's IndexedDB (`shape-layouts`) for the same commits, so that it is not worked out again. Nothing is written beside the graphs: no layout files.
- The export menu (the arrow in the bar) has "Whole page · HTML": one file, the page with the graph shown (and its layout) inlined, which opens without the server.
- The page shows followed repositories only; any two commits of a followed repository can be compared on request (`GET /api/repos/<name>/compare`).

## Review state

The review page keeps a reviewed mark and a note per merge request. The service keeps them in its database, per repository and, with sign-in, per account (`GET` and `PUT /api/repos/<name>/review`, see `api.md`), as one JSON object:

```json
{
  "epic-8": { "reviewed": "ddf00a3c...", "note": "Seed looks fine; check the realm name.", "at": "2026-12-04T13:40:00.000Z" }
}
```

- the key is the merge request's `id`;
- `reviewed` is the `head` the merge request had when it was marked reviewed, or absent; when the branch has moved since, the page shows "changed since reviewed" instead of reviewed;
- `note` is free text; `at` the time of the last change.

Without sign-in there is one shared state; with it, an account without a state of its own starts from the shared one. The old files `review.json` and `review.<account id>.json` beside each `index.json` are imported once when the database is empty (see `docker.md`) and renamed `*.imported`.

When the page cannot reach the service (a page saved as one file), it keeps the same object in the browser's `localStorage`, under `shape-review:<repo>:<target>`.
