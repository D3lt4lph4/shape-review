# Plan: a living graph of a service, for reviewing merge requests

Status: draft. The direction is agreed; the open questions at the end are not answered yet.

## Goal

Reviewing a merge request (MR) as a line diff hides what matters most: architecture, file naming and organisation, and algorithms. This tool shows the shape of a service as a picture you can zoom into, and shows what an MR changes in that shape. The line diff is still there, but you reach it last.

## What was decided

- **The view is a living graph.** Each class is a dot. Each module is a cluster of dots that drifts slowly. Links between modules are faint curves. It should not look like a boxes-and-arrows diagram.
- **One view, zoomed.** There are no separate screens per level. Clicking a module glides into it, and its class names and the links between its classes appear. Going further opens the lines of one class.
- **The MR is shown on the graph.** Added, removed and changed classes and links are coloured. A module that changed inside is marked.
- **Libraries are part of the graph.** The tool flags libraries that do the same job, such as two HTTP clients, and shows where each is used.
- **Look:** the Blueprint colours (dark navy ground, pale blue lines, green for added, orange for removed, yellow for changed).
- The living graph is "not exactly it" yet. It will be amended once there is a real one to react to.
- **The code to review is Java (back end) and Vue 3 with TypeScript (front end).** A typical code base is about 100 files of about 1000 lines each, so about 100,000 lines.
- **The extract-and-compare half is written in Rust**, as a command-line program. The viewer is a plain JavaScript web page.

## What the facts imply

- About 100 files means one or two hundred dots. One dot per class or component stays readable, so no grouping is needed yet.
- Files of 1000 lines are large. Dot size should reflect the number of lines, and zooming into a class should show its methods before its lines.
- Java and TypeScript both declare their imports, so links between classes can be read from imports without resolving types. That is accurate enough for the prototype.
- Libraries are read from the build files: `pom.xml` or `build.gradle` for Java, `package.json` for the front end.
- The view follows the real package tree (see "Towns" below). The first rule, "a module is the first package below the base package", only fitted repositories laid out like btlr and was dropped.

## What was set aside

- A text-only shape report on the MR, and CI rules for allowed dependencies. Both are cheap and could be added later from the same data.
- Stacked 3D floors, nested spheres, a focus stack and a territory map. These were sketched and not chosen.
- Explaining algorithm changes. Nothing here covers it yet; it needs its own design.

## How it would work

1. **Extract.** Read the code at one commit and produce a graph: modules, classes, the links between them, and the libraries each module uses.
2. **Compare.** Extract at the MR's base and at its head, then compare the two graphs. The result is one graph where every node and link is marked as unchanged, added, removed or changed inside.
3. **Show.** A local web page draws that graph as the living graph and handles zoom. Clicking a class shows its line diff.

Steps 1 and 2 produce a plain data file. The viewer only reads that file, so the two halves can be built and changed separately. The same file could later feed a text report, CI rules, or the review of code written by agents.

## First prototype

Scope: one real service, one real MR, on one machine.

1. Extract the graph of the service at two commits, for Java only. Vue and TypeScript come second, through the same graph file.
2. Compare them and write the result to a JSON file.
3. Draw it as the living graph in a local web page: drift, zoom into a module, colours for the change.
4. List libraries that overlap, from a small hand-written table of which libraries do the same job.

Not in the prototype: integration with the MR platform, more than one language, line diffs inside the viewer, algorithm descriptions.

Done when: opening the page for a real MR shows where the change sits in the service and which links and libraries it adds or removes.

## Architecture

Two halves joined by one file.

1. **Graph file.** The contract between the halves, described in `docs/graph-format.md`. It lists modules, classes, libraries and links, each with a status.
2. **Extractor (Rust).** Reads the source at one commit and produces a graph. One parser per language behind a common interface: Java first, Vue and TypeScript later.
3. **Git reader (Rust).** Fetches the files of any commit from the repository's history, so the tool never touches the working folder.
4. **Comparer (Rust).** Takes the graphs of two commits and fills in the statuses.
5. **Library roles (data file).** A hand-written table of which libraries do the same job, used to flag overlaps.
6. **Viewer (JavaScript page).** Loads the graph file and draws the living graph.

The Rust code is one crate in six layers, each using only the ones before it: `model`, `hosting`, `extract`, `graph`, `review`, `cli` (see the status of 2026-12-06, the layers). It can be split into several crates later.

```
src/       the Rust program
viewer/    the web page
data/      library roles table
docs/      graph file format
mockups/   early drawings
```

A backend service and a database come later, when there is something git does not hold: review state (comments, approvals), several people or agents posting results, webhooks from the MR platform, or questions across time and repositories. The Rust code stays a library so that an HTTP server can call it and return the same JSON. The database starts as SQLite.

## Order of work

1. Extract btlr's Java at one commit and write the graph file.
2. Draw that graph in the viewer.
3. Compare two commits and colour the changes.
4. Flag overlapping libraries.
5. Add Vue and TypeScript.
6. Connect it to the MR platform.

## Status (2026-11-29)

- The test repository is btlr (`C:\Users\Benjamin\Documents\git\btlr`), comparing `epic-8-phase-4-frontend` to `main`. The tool only reads it.
- Steps 1 to 3 of the order of work are done for Java. Step 4 is half done: the roles table and the overlap check exist, but btlr has no overlapping libraries to show.
- **Rust** is installed under `F:\Tools\rust` (stable, GNU toolchain). There is no C compiler on the machine, so the program uses only pure-Rust crates: it runs the `git` executable and reads Java with its own lexer.
- **The `shape` program** (`src/`) reads a repository at two commits and writes the graph file. `shape diff --repo <path> --base <ref> --head <ref> --out <file>`. It has 48 tests.
- **The viewer** (`viewer/`) draws the living graph from that file. It has 6 tests on the layout. It was checked through headless screenshots; touch gestures and the animation have not been tried by anyone yet.
- **On btlr:** 87 packages under 9 main ones, 177 classes, 427 links, 15 libraries. The branch adds 17 classes, changes 28, adds 59 links and removes 2.

- **Class information (format version 2).** After trying the first graph, the user said it did not show the purpose of each class or why classes are linked. The graph file now carries, for each class, its type, role, annotations, the first sentence of its Javadoc, its fields and its methods with their own status; and for each link, the reasons it exists (extends, implements, holds, takes, returns, throws, creates, annotated, references). The viewer shows these in the details panel, draws link direction and type, highlights by role or type, and shows a selected class's methods around it. The Rust program has 80 tests and the viewer 11.
- On btlr every class has a Javadoc sentence, and 153 of 177 get a role from `data/class-roles.toml`. The 24 without one are mostly enums and plain domain classes.

- **Sparser views.** The user found the graph too packed ("just dots everywhere"). The viewer now follows one rule: at each zoom level it draws about ten things, every one named, with a sentence above the picture saying what the branch does there. Unchanged things are muted, and overflow goes into named chips.
- **Towns (format version 3).** The user asked whether the view only worked because btlr is organised by business module then layer (it did), and proposed "towns": the main packages, which you zoom into. The graph file now carries the real package tree, and the viewer is one view where you are always inside a package and see its sub-packages as towns and its classes by name. Links leaving the package are grouped by destination in a strip at the bottom. A package can carry a description from its `package-info.java`; btlr has none yet. The earlier view modes were removed. The Rust program has 89 tests and the viewer 17.
- **Member kinds.** The user remarked that the class level did not tell kinds of attributes and functions apart. Each field now has a kind (dependency, state, constant, record component), a visibility and a status; each method a kind (constructor, entry point, operation, internal helper, accessor, override, factory). The class level shows fields and methods in separate named groups with different shapes, public solid and private hollow. The rules are in `docs/graph-format.md` and the annotation lists in `data/member-kinds.toml`. The Rust program has 103 tests and the viewer 22.
- **Calls versus made of.** The user remarked that linked classes did not tell "I own an attribute of this type" from "I need to call this service". The Rust program now detects which methods a class calls on another (a `calls` relation and a list of called methods, each with a status). The viewer gives every link a nature: is a, calls, made of, or handles, and groups the linked classes that way, with the called methods under each called class. A dependency that is held but never called is noted. The Rust program has 122 tests and the viewer 28.
- **Later viewer rounds.** The class level dropped the "Handles" and "Uses" headings. The root is laid out by dependency with plain labelled arrows for what the branch adds or removes. An experimental "Big picture" mode shows the working classes of a package in bands; the user did not like its feel.
- **One map (proposal).** The user asked for everything in one map you zoom into. `mockups/one-map.html` draws all of btlr that way in two layouts, nested bubbles and nested blocks: names and then class contents appear as you zoom, and only the links the branch changes are drawn until you select something. Awaiting the user's reaction.
- **Call stacks (proposal).** The user asked for a view that starts from the endpoints and walks down the call stack. The graph file now says which method makes each call (`from` on a called method) and which of its own class's methods a method calls (`callsSelf`). `mockups/call-stack.html` lists the entry points with how many steps the branch changes under each, and opens one as a tree of calls. Each method also carries the first sentence of its Javadoc (or its `@Operation` summary) and, for REST endpoints, the verb and path; the page shows them, so a stack reads as documentation. On btlr 260 of 574 methods have a description; of the 141 the branch adds or changes, 67 had Javadoc. The Rust program has 140 tests.
- **Merged page (proposal)**: `mockups/review-app.html`, built from the two proposal pages by `mockups/build-review-app.py`. Two tabs, Entry points and Map. A stack can be shown on the Map tab in its own layout (only its classes, top to bottom by call depth), each step has a `map` button, and a class selected on the map lists the entry points that reach it. Checked with screenshots only; touch is untested.

## Status (2026-12-04)

All of this is uncommitted, on the branch `feat/complexity-rust-mr-list`. The Rust program has 216 tests and the viewer 43.

- **Complexity (format version 4).** Each method carries its branches, deepest nesting and loop depth, with the values before the branch when it changed, and each call says whether it is made inside a loop. The call-stack page shows a number only when it says something, marks the heaviest step, and can order the entry points by heaviest step or by what the branch made heavier. The rules are in `docs/graph-format.md`. On btlr the heaviest method is `McpToolsProvider.createWorkflowTool` (24 branches, nested 4 deep), and the branch made 6 existing methods heavier.
- **Rust reader.** `shape` reads Rust as well as Java, picked from the files at the commit or with `--lang`. A module is a package; a struct, enum or trait is a class; a module's free functions sit in one node of type `module`. Entry points are `fn main`, the `pub` functions of `lib.rs` and the functions called from a clap subcommand. `viewer/data/shape.json` is the tool reading itself at `74e4994`: 14 modules, 63 types, 151 links. It must be regenerated once this work is committed, because the tool only reads committed code.
- **MR list.** `shape mrs --repo <path> --out-dir <dir>` treats every branch not merged into the target as an MR, compares it from its merge base, and writes one graph file per MR plus `index.json` (described in `docs/mr-index.md`), reusing files whose commits have not moved. The merged review page opens on that list, moves to the previous or next MR, and keeps a reviewed mark tied to the head commit and a note per MR: in `review.json` when served by `mockups/serve.mjs`, in the browser otherwise. `mockups/review-standalone.html` is the same page with the btlr data inlined. (replaced on 2026-12-06, see "Status (2026-12-06, shape as the single backend)")

Not done or not checked:

- An MR is a git branch, not a real pull request: no titles or open/closed state. That needs the GitHub API and a token.
- The rule for "an entry point is touched" exists twice, in `src/graph/summary.rs` and in the call-stack page. They agree on btlr and must be changed together.
- Rust call detection misses calls on the result of another call, on variables with no written type, and on names bound by patterns. Only a single-crate layout was run for real.
- Complexity is syntax only: a stream held in a variable is not seen as a loop, and recursion is not a loop.
- Nobody has tried the pages by touch. They were checked with headless screenshots at phone width.

## Status (2026-12-05)

The work of 2026-12-04 is committed on `main` (`171dcbe`). What follows is uncommitted, on the branch `feat/vue-and-remaining`. The Rust program has 271 tests and the viewer 43.

- **Vue 3 and TypeScript reader.** A repository with several languages gives one graph, each language under its own tree and every node marked with `lang`. A `.vue` file is a component (props, emits, state, functions); a `.ts` file is a store, a composable or a module. Entry points are routes, event handlers (inline ones included), hooks, watchers and `main.ts`, told apart by `trigger`. A front-end HTTP call carries its verb and path and is linked to the Java endpoint with the same ones (`requests`); on btlr all 27 match, so a stack runs from a click into the Java service.
- **Method lines.** Added, changed and removed methods carry their source (`--source changed|all|none`), and a stack step opens its lines in place, as a line diff when changed.
- **Libraries.** Each class has `uses` links to the libraries its imports name (Java through `data/java-libraries.toml`), and an overlap says where each library is used.
- **Touched entry points.** Computed once, in `src/graph/stacks.rs`, and written into the graph; the page and the MR index read it. The page still walks the steps itself to draw the tree.
- **Findings.** `src/graph/findings/` writes a ranked list of at most ten sentences per graph (loops between modules, requests or repository calls inside a loop, methods made heavier, entry points gone or changed, new modules and dependencies). It is the first tab inside an MR, each finding with a jump to the stack step or the map.
- **Placed map.** It is the Map tab of the review page for all languages. `node mockups/build-layouts.mjs` computes the layouts with elkjs after `shape mrs` or `shape snapshot`. `one-map.html` is no longer in the merged page. (replaced on 2026-12-06, see "Status (2026-12-06, shape as the single backend)")
- **Pull requests.** `shape mrs` reads title, link, state and base branch through `gh` when it is installed and signed in. Tested with fixtures only: `gh` is not on this machine.
- **Standalone pages.** `python mockups/build-standalone.py` builds `review-standalone.html` from an MR folder, or `shape-standalone.html` from one graph file (the tool reading itself). (replaced on 2026-12-06, see "Status (2026-12-06, shape as the single backend)")

Not done or not checked:

- A real `gh` run. It needs `winget install GitHub.cli` and `gh auth login` once.
- Explaining an algorithm change in words. The page shows numbers and lines, not a description.
- A database for review state: still a file or the browser. (replaced on 2026-12-06, see "Status (2026-12-06, shape as the single backend)")
- Rust workspaces were run on a rebuilt copy of clap's four crates, not on a project of the owner's.
- Findings only see detected calls: two loop findings on btlr have a map jump but no stack jump.
- `build-placed.mjs`, `placed.template.html`, `placed-map.html` and `build-findings.mjs` are the December mock-ups, now replaced, and still carry their own copies of the rules.
- Nobody has tried the pages with a real finger: pinch, drag and turning the phone.

## Status (2026-12-05, repositories and platforms)

The Vue reader, findings and placed map are committed on `main` (`f0f95de`). What follows is uncommitted, on the branch `feat/repositories-and-platforms`. The Rust program has 305 tests. The contract is in `docs/repositories.md`.

- **Settings.** `shape.toml` (kept out of git) lists platforms (GitHub, GitLab including self-hosted, or plain git) and repositories (a clone URL or a local path, with platform, project and target inferred when left out). A platform names the environment variable that holds its token; the token is never written anywhere. `shape platform ...` and `shape repo ...` manage the file. (replaced on 2026-12-06, see "Status (2026-12-06, shape as the single backend)")
- **Sync.** `shape sync` keeps the tool's own bare mirror of each repository under `repos/`, fetches it without ever prompting, reads the open merge requests from the platform (`gh` or `glab`, else the token through `curl`), compares each from the merge base with its own target, and writes `viewer/data/<name>/` and `viewer/data/repos.json`. With no platform access a repository falls back to its unmerged branches. The owner's working clones are never written to.
- **Page.** The review page opens on the repositories, each leading to its merge requests. When served by `mockups/serve.mjs` it has a settings screen to add, edit, disable, remove and sync repositories and platforms, with live progress. `review-standalone.html` now holds every enabled repository, read-only. (replaced on 2026-12-06, see "Status (2026-12-06, shape as the single backend)")

Not done or not checked:

- GitLab, `gh` and the token route have only run on sample data: there is no `gh`, `glab` or token on this machine. btlr over SSH from GitHub fetched its two pull-request refs, but without API access they are listed as branches.
- The settings screen and the sync button only work on the page served from the PC, which listens on that PC alone. Nothing syncs on a schedule.
- Nothing stops two syncs at once when one is started from a terminal and one from the page.
- A platform can be added and removed but not edited.

## Status (2026-12-05, Docker and sign-in)

Uncommitted, on the same branch. The contract is in `docs/docker.md`.

- **Docker.** `docker compose up -d --build` runs the page's server with the `shape` program (one image, `Dockerfile`), Keycloak and its PostgreSQL. Secrets and the first account come from `.env` (kept out of git; `.env.example` is the model). The settings, mirrors and data live in the `shape-home` volume. Local clones are mounted read-only under `/sources`; an SSH key goes in `docker/ssh/`. (replaced on 2026-12-06, see "Status (2026-12-06, shape as the single backend)")
- **Sign-in.** `mockups/auth.mjs` does OAuth2 (authorization code with PKCE) against Keycloak: nothing is served without a session, the ID token's signature, issuer, audience, expiry and nonce are checked, and the session is a cookie. Accounts with the realm role `shape-admin` may change settings and sync; every account keeps its own review marks. `serve.mjs` reads its address, home folder and program from the environment and refuses to listen beyond 127.0.0.1 without sign-in. `node --test mockups/test/auth.test.mjs` runs 8 tests against a stand-in provider. (replaced on 2026-12-06, see "Status (2026-12-06, shape as the single backend)")
- **Mock-ups of the next front end**, for the owner to validate before anything is built: https://claude.ai/artifact/SE9oRXueSqMC3mRZpbg1nV, one page for the web interface and one for a phone app. They add: a home that picks the repository, the project on `main` without comparison (overview, entry points, map), an export menu (JSON, SVG, PNG, Mermaid, standalone HTML, Markdown summary), and a settings area with repositories, platforms and sign-in.

Checked on 2026-12-05: the Rust program's 305 tests pass on the staged change; the stack was built and started, the first account signed in through the real Keycloak, and a repository mounted under `/sources` was added and synced from the page's API.

Not done or not checked:

- Plain http on this computer only. Reaching it from the phone needs TLS in front (see "Limits" in `docs/docker.md`).

## Status (2026-12-05, the validated front end)

Uncommitted, on the same branch. The owner validated the mock-ups; this builds them. The Rust program has 312 tests; `node --test mockups/test/*.test.mjs` runs 11 (sign-in, the project split); `node mockups/test/check-page.mjs <server> <repo>` drives the page in headless Chrome at a computer's and a phone's width (42 checks).

- **Navigation.** One bar, across the top on a computer and along the bottom on a phone: merge requests, project, documentation, settings; the home lists the repositories as cards or rows. On a wide screen the findings stay on the left of the map.
- **The project on the target branch.** `shape sync` writes `project.json` (a snapshot of the target's tip, reused until it moves) and a `project` block in the index; the page shows it with an overview in place of the findings.
- **Projects inside a repository.** Every class carries `project`, worked out from where its source root is (`backend/src/main/java/...` is `backend`), and the page shows one project at a time, each with its own map. On btlr: `backend` (160 classes) and `frontend` (93).
- **Export**: graph JSON, map as SVG or PNG, Mermaid, Markdown summary, standalone HTML, all made in the browser.
- **Settings, Sign-in tab**: the provider in force, who has signed in, and changing the issuer, client, role and session length (kept in `auth.json`; the secret stays in the environment). (replaced on 2026-12-06, see "Status (2026-12-06, shape as the single backend)")
- **Documentation per language** (`mockups/help.html`, the Docs tab): where files must be, what gives a class its role and makes a method an entry point, how to describe things, and what to write so that calls are seen.

- **Modules.** The owner found `extract` too large a box on the tool's own map (120 of 202 types). The Java reader moved into `extract/java/` beside the two others (and `cargo.rs` into `extract/rust/`), and what every reader implements and produces (`LanguageExtractor`, `ParsedFile` and its parts, `Language`) into `extract/core`, which depends on `model` only. Every class now names its `module`, and an oversized module (most of its project, or a third of it and three times the next one) is drawn as its larger sub-packages, together in a frame named after it: `core`, `java`, `rust`, `typescript` and the rest inside `extract`, once this is on `main`. The Rust program has 319 tests.

- **Branches first.** The owner wants to see the changes of any branch and, when it has one, its merge request. The repository page is one list of unmerged branches, each with its merge request on its row and in its panel, instead of merge requests followed by the other branches.

## Status (2026-12-06, the layers)

On the branch `refactor/layers`, one commit per step. After the readers, the owner saw that the rest of `src/` was a row of small boxes on the map, and that `roles` sat outside `extract` for no reason. The whole crate is now six layers, each using only the ones before it:

- **`model`**: the languages and the graph file types, with the format version.
- **`hosting`**: the world outside the program: `proc` (other programs, with a time limit), `git`, `settings` (`shape.toml`), `platform` (merge requests; the reading of pull requests with `gh` came here from `mrs`).
- **`extract`**: source of one commit to a snapshot. `core` is renamed `contract`; the class roles and member kinds tables live in `assemble/roles`, the Java libraries table in `java/libraries`.
- **`graph`**: snapshot to graph. `build` (the two builders, which were in the crate root), `diff/` and `findings/` (each one file per section), `projects`, `modules`, `stacks`, `library_roles`, `summary` (from `mrs`), `tables` (the one place that reads a table file).
- **`review`**: what the page reads: `mrs` and `sync`.
- **`cli`**: the command line; `main.rs` only calls it.

- **One more contract**: `GraphPass`, implemented by `Projects`, `Modules`, `Stacks` and `Findings`, with one ordered list (`graph/passes.rs`) where both builders called the four steps one by one.
- **Gone**: the three two-way dependencies (`extract` and `roles`, `extract` and `model`, the crate root and `mrs`/`sync`). The crate root only declares the layers.
- **The module rule, changed once the layers were in**: with `Language` in `model`, `extract` fell to 138 of 284 types, under half and under three times `graph` (49), so the map drew it as one box. A module between a third and half of its project is now split when it is at least twice the next largest (it was three times). Nothing changes for btlr or for the fixed commits of the comparison.
- **Proof that nothing changed**: the same comparison as for the readers, with what `shape mrs` writes added to it; identical after every step. 383 tests.

Found on the way and left alone: the Rust reader does not follow a `pub use` at the crate root, so a call to `shape::diff_graph` made no link on the map (callers now name the real path); `platform/github.rs` and `platform/gh_pulls.rs` are two ways to read pull requests and could be one.

## Status (2026-12-06, the readers reorganised)

On the branch `refactor/extract-contracts`, one commit per step, not merged. The owner saw on the tool's own map that the shared lexer called itself a Java lexer, that the Rust and TypeScript readers repeated each other, and no inheritance. A read of the code confirmed the structure was missing (one trait in the whole crate) and that real copy-paste was limited; the plan he approved is in the commits.

- **Layout of `src/extract/`**: `contract`, first named `core` (what a reader produces, and the contract to read a language), `syntax` (token machinery that names no language: tokens, the one lexing loop, the token helpers, the complexity counter, doc comments), `assemble` (classes and links from parsed files, for any language), then `java`, `rust`, `typescript`. `mod.rs` only reads a snapshot and picks a language's reader and rules. Readers depend on `assemble`, `syntax` and `core`; none of those names a reader.
- **Four contracts, each implemented once per language**: `LanguageExtractor` (reading), `LexRules` (lexing), `TokenCursor` (token helpers as default methods), `AssemblyRules` (what the assembly asks of a language). Twelve implementations where there were three.
- **Gone**: three copies of the lexing loop, 22 copied token helpers, 14 places where shared code matched on the language or called a reader, a TypeScript type in `core`, Rust and Java words in the complexity counter.
- **Kept per language on purpose**: the grammars, name resolution, build files, and the rules that look alike but differ (`skip_angle`, the doc comment before a declaration, end of statement).
- **Proof that nothing changed**: `scripts/golden.sh` compares the graphs, every parsed file and the assembled snapshot of btlr (main and four branches) and of this project at a fixed commit with a baseline written before the first move; it stayed identical after every step. 65 tests were added first to pin behaviour nothing pinned (384 in all). Old and new lexers were compared token for token on 981 files before the old ones were deleted.
- **The map** draws inheritance between modules as a dashed arrow with a hollow head, and names what a class implements.

Found on the way and left alone, since the reorganisation changes no behaviour: the Java lexer reads `0..n` as one number; Java ignores a doc comment placed after annotations while Rust takes it; a TypeScript regular expression right after a `}` is read as a division; the Rust reader's tests lex their snippets with the Java lexer.

Not done or not checked:

- No repository followed so far has platform access (no token, no `gh`), so no real merge request has been shown: the merge request rows were checked with sample data.
- The findings still speak of the packages right below the root, not of the parts a module is split into.
- The desktop lists are rows in a wider column, not the table of the mock-up.
- With one project shown, a front-end call stack stops at its request instead of walking into the back end.
- A project is found from the source root only; nothing in the settings renames or groups projects.
- The PNG export and the downloads were not tried on a real phone; the page check covers what the files hold, not the saving.
- The documentation pages are written by hand from `docs/graph-format.md` and `data/*.toml`; a change to those tables does not update them.
- Nobody has used the pages with a real finger yet.

Known limits:

- Call detection reads syntax only. It misses calls on the result of another call, including through `Optional`, and calls on `var` variables.
- "Calls" mixes services asked to do work with data objects whose getters are read.

- Member kinds come from syntax and naming. A collaborator from a library (such as `ObjectMapper`) counts as state, and entry points that no annotation marks count as internal.
- An enum shows no members, because enum constants are not in the graph file.

- At the root of btlr the towns overlap and the links between them cross.
- A deep package tree takes several taps to reach a class (up to four in btlr).
- Nobody has tried tapping, the zoom transition or the breadcrumb yet. Only still screenshots were checked.

- With a class selected on real data, the method names and the neighbouring class names crowd each other.
- Relations are read from the syntax without resolving types, so `creates` and `references` are approximate.
- A class with no Javadoc has no purpose line. An AI-written summary was considered and left for later.
- A method whose parameters change shows as one removed and one added method.
- A class name mentioned only in a comment or Javadoc `{@link}` is not a link.
- Libraries are listed but not linked to the modules that use them.
- `Cargo.toml` pins a few crate versions, because newer ones need build tools this machine lacks. A plain `cargo update` may break the build.
- Each file is read with its own `git` process, so a large repository will be slow.
- Zooming stops at the method names. The lines of a method are not shown.

## Status (2026-12-06, shape as the single backend)

On the branch `feature/serve`, one commit per step, not merged. The Node server and the pre-computed layouts were a second program next to `shape`. Now `shape serve` is the one backend; the contract is `docs/api.md`, and `docs/docker.md` and `docs/repositories.md` describe running it.

- **The service** (`src/service/`). `shape serve` serves the review page and its layout worker, both built into the program, and a REST API under `/api/` (21 endpoints: status, repositories, branches and graphs, compare, review marks, platforms and tokens, sync, sign-in settings). The page reads only those endpoints. Sign-in through OpenID Connect (`src/service/auth/`) moved in from `mockups/auth.mjs`; sessions are in memory. A sync runs inside the service and its lines are streamed as NDJSON.
- **The database.** State lives in shape's own PostgreSQL database (`SHAPE_DATABASE_URL`; migrations in `src/hosting/db/migrations/`, access in `src/review/state/`): platforms, repositories, the last sync results, review marks, sign-in settings, accounts. Graphs and git mirrors stay files in the home folder. At the first start with an empty database the old files (`shape.toml`, `viewer/data/repos.json`, `auth.json`, `review*.json`) are imported once and renamed `*.imported`. One sync at a time, by a lock in the database that `shape sync` and the service both see.
- **Encrypted tokens.** A platform's token is typed once (settings screen, `PUT /api/platforms/{name}/token`, or `shape platform token <name>` on standard input), sealed with XChaCha20-Poly1305 under `<home>/secret.key`, stored in the database and never returned; listings say `tokenSet` and `tokenReadable`, and the service warns at start when the key was lost and tokens cannot be opened. `token_env` and `tokens.env` are gone.
- **Layout in the browser.** The map layout is worked out by a Web Worker (`/layout-worker.js`, elkjs) and kept in IndexedDB; the sync's layout step, `--no-layout` and the `<id>.layout.json` files are gone. The page's "Whole page · HTML" export replaces the standalone pages.
- **The Node server removed.** `mockups/serve.mjs`, `mockups/auth.mjs`, `mockups/build-layouts.mjs`, `mockups/build-standalone.py` and `shape-standalone.html` are deleted. The role tables are built into the program (`--roles` and the like override them by file). The image runs `shape serve`; `docker-compose.yml` has a `shape-db-init` step that makes the role and database `shape` on the stack's PostgreSQL server.
- **Tests in Docker.** Development and every test run in a container with a throwaway PostgreSQL: `bash scripts/dev.sh <command>` (`docker-compose.dev.yml`, `docker/dev.Dockerfile`).

Known and left open:

- No key rotation. Whoever can read both the home volume (the key) and the database (the sealed tokens) can read the tokens. Losing `secret.key` means typing the tokens again. The database password and the OIDC client secret still come from the environment.
- No overall time limit on a sync; each step has its own.
- Slow clients are only partly bounded, so exposing the service to the internet needs a reverse proxy with timeouts in front.
- Sign-in requests are not rate limited (a flood of `/auth/login` can fill the table of pending sign-ins), and `/auth/logout` is a `GET`: it refuses a request the browser marks cross-site, but a browser that sends no `Sec-Fetch-Site` can be signed out by another site.
- One read failure of a service test was seen once in about 70 runs and not reproduced in 170 more; its cause is not known.
- The time the phone takes to lay out a large map is estimated (3.5 to 4.5 s the first time), not measured.
- `scripts/golden.sh` needs old commits (`SELF_REV`, `SELF_BASE`) that exist only in the owner's local backup branch, so it cannot run from a clone of this repository.

## Open questions

- **Installing Rust.** Where and how to install it on this machine.
- **MR platform.** GitLab, GitHub or another? Only needed after the prototype.
- **Other layouts.** The tool has only been run on btlr. It should be tried on a repository organised by technical layer, on one with several Maven modules, and on the Vue front end.

## Design references

- Mock-up of the four early options: `mockups/review-options.html` (deleted with the other early mock-ups on 2026-12-06; it is in the git history)
- Design canvas with every visual proposal, including the living graph: https://claude.ai/artifact/9JWqfiJgf1ZJy2HuZz8vbk
