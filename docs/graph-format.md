# Graph file format (version 18)

The graph file is the contract between the two halves of the project. The extractor writes it and the viewer reads it. It is one JSON object.

`shape mrs` writes one graph file per merge request and an index that lists them, described in `mr-index.md`.

The extractor reads Java, Rust and TypeScript (with Vue single-file components), and one graph can hold several of them (see "Several languages"). Most of this page uses Java words (package, class, Javadoc); "Rust" and "TypeScript and Vue" near the end say how those map onto the same format.

```json
{
  "version": 18,
  "repo": "btlr",
  "base": { "ref": "main", "commit": "fff906d" },
  "head": { "ref": "epic-8-phase-4-frontend", "commit": "7edacbf" },
  "nodes": [],
  "links": [],
  "overlaps": [],
  "findings": [],
  "projects": []
}
```

`base` is `null` when the file describes a single commit. Every status is then `"unchanged"`.

Version 3 replaced the fixed "module" and "layer" levels of versions 1 and 2 with the real package tree: `package` nodes take the place of `module` nodes, a class's `parent` is its package, and `layer` is gone.

Version 4 adds, without changing anything else, how complex each method is (`complexity`, `complexityBefore`) and which calls are made inside a loop (`inLoop` on a called method, `callsSelfInLoop` on a method). A version 4 file is a version 3 file with more fields, so a reader of version 3 can read it by accepting both numbers.

Version 5 adds the functional model of the repository (see "The model"): six kinds of node, five kinds of link, `modelRefusal` on the graph, and `element` on findings and their evidence. A repository without a model file has none of them. A reader keeps the kinds of node it does not know, or at least does not fail on them.

Version 6 reads that model from the TLA+ files of the repository (see "The model"). It adds the `part` nodes and the `holds` links, `cover`, `definition` and `place` on the elements, `modelFaults` on the graph and the finding `modelUnclassified`; actions and invariants have `reads` links and state functions have `builtFrom` links. Two fields changed: an element has `models`, a list, in place of `model`, since models may share a definition; and a test in `statedBy` has `match`, as a code reference does, in place of `fileExists`.

Version 7 adds `heldParts` on variables and on the fields of parts: the parts each holds, and how many. Nothing else changed.

Version 8 adds `references` on the fields of parts: the parts a field holds the name, key or identifier of. It also adds the kind `invariantOverTwoParts` to `modelFaults`. Nothing else changed.

Version 9 adds `matches` on the graph, the fields of two parts that the model compares, and `unfollowedComparisons`, the comparisons that could not be followed to their fields. Nothing else changed.

Version 10 reads a TLA+ model that is split over the folders below `model/tla/` as well as one written in that folder alone, and adds `section` on the elements: the folder and the file each stands in. Nothing else changed.

Version 11 adds `computed` to the values of `cover`, and no longer says `checked` of everything a `.cfg` file makes TLC evaluate.

Version 12 adds the kind of node `eventually`, which version 11 wrote as an `invariant`; `area`, `inSteps` and `oneStepReason` on actions (see "Actions in steps"); `name`, `code` and `testedBy` on assumptions, an assumption with a name having it in its id in place of its sentence; the kinds `stepsWithoutAction` and `stepsWithoutGuard` of `modelFaults`; and the finding `guardWithoutMechanism`. A name of a `.sql` file is found only when the file declares a table or an index of that name.

Version 13 adds `actors` on actions and `served` on variables and state functions, and the kind `actionWithoutActor` of `modelFaults`.

Version 14 adds `actors` on the graph: the actors, which the model now declares itself. The `actors` of an action are the names of declared actors, no longer `owner` and `program`. It also adds the kinds `undeclaredActor`, `actorWithoutAction`, `actorDeclaredTwice`, `actorWithoutSentence` and `noActorsModule` of `modelFaults`.

Version 15 adds `httpContract` on the graph: the routes that follow from the TLA+ model (see "The HTTP contract"). Nothing else changed.

Version 16 adds `readers` on served variables and state functions: the names of the actors that read each, which `@served` now gives. It also adds the kinds `servedWithoutReader`, `programAsReader` and `readerNamedTwice` of `modelFaults`; `undeclaredActor` and `noActorsModule` now tell of readers too, and `actorWithoutAction` no longer tells of an actor that only reads. The routes did not change.

Version 17 adds `processes` on the graph: the lives of the members of kept collections through a status, read from the TLA+ model (see "Processes"). Nothing else changed.

Version 18 changes the routes that follow from a model (see "The HTTP contract"): a collection is also read as a list, a selection of a variable is read at the address of the variable with a `query`, one record per member of a collection joins the routes of the collection (`joinedElements`), and the methods `PATCH` and `DELETE` change and remove one member. It adds the kinds `joinsUnservedCollection` and `joinedForOtherReaders` of faults of `httpContract`.

The TypeScript reader added, still in version 4 because every addition has a default and no existing field changed shape: `lang` on class and package nodes, the class types `component`, `store` and `composable`, the field kind `event`, the relations `requests` and `renders`, and `trigger` and `request` on methods. A reader that does not know them can ignore them. Later additions in the same way: `source` and `sourceBefore` on methods; `uses` links from classes to libraries (the format always allowed `uses` links, but no graph had any), and `usedIn` on overlaps; `touched` and `stack` on methods (see "Call stacks"); `findings` (see "Findings"), which a reader of an older file takes as absent rather than empty; `project` on class nodes and `projects` on the graph (see "Projects"), absent in an older file. A graph of a repository with several languages has a common top package above the language roots (see "Several languages"), so the root of a language's tree then has a parent.

## Nodes

Every node has `id`, `kind`, `name` and `status`.

| kind | id | extra fields |
|---|---|---|
| `package` | `pkg:<full package name>` | `parent`, `summary` |
| `class` | `cls:<fully qualified name>` | see below |
| `library` | `lib:<group>:<artifact>` | `group` |
| `model`, `variable`, `part`, `action`, `stateFunction`, `invariant`, `eventually`, `assumption` | see "The model" | see "The model" |

Class and package nodes also carry `lang`: `java`, `rust` or `typescript`, the language of the class (of the classes below the package). It is absent on the common top of a graph with several languages, and a reader of an older file should take a missing `lang` on a class as `java`.

`status` is one of:

- `unchanged`
- `added`: exists only at head
- `removed`: exists only at base
- `changed`: exists at both, with different content.

### Package nodes

The packages form a tree. Zooming in the viewer follows this tree.

- The root is the longest package prefix shared by every class, for example `com.btlr`. Its `name` is that full prefix and its `parent` is `null`. When the classes share no prefix, the root has the id `pkg:` and the name `(root)`.
- Every package below the root that contains a class, directly or in a sub-package, has a node. Its `name` is its last segment, such as `action`, and its `parent` is the id of the package one segment up. Packages that only contain sub-packages are included, so the chain of parents is never broken.
- `summary` is the first sentence of the Javadoc in the package's `package-info.java`, cleaned the same way as a class summary. An empty string when there is none.
- `status` is worked out from every class below the package, at any depth: `added` when all of them are `added`, `removed` when all are `removed`, `changed` when at least one is not `unchanged`, and `unchanged` otherwise.

### Class nodes

Where the class lives and how big it is:

- `parent`: the id of the package that declares the class.
- `project`: the id of the project the class belongs to (see "Projects").
- `file`, `lines`: the source file and its length at head, or at base for a removed class.
- `linesAdded`, `linesRemoved`: from the line diff of the file. 0 for an unchanged class.

What the class is. All of these describe the class at head, or at base for a removed class:

- `type`: `class`, `interface`, `enum`, `record` or `annotation`; for Rust also `module` (see "Rust"); for TypeScript also `module`, `component`, `store` and `composable` (see "TypeScript and Vue").
- `abstract`: `true` for an abstract class, otherwise `false`.
- `annotations`: the simple names of the annotations on the type declaration, without `@`, in source order. For example `["Service", "RequiredArgsConstructor"]`.
- `role`: a short label for what the class does in the application, such as `REST controller`, `Service`, `Repository`, `Entity`, `Configuration`, `Exception` or `DTO`. It is derived from the annotations and supertypes through the table in `data/class-roles.toml`. An empty string when no rule matches.
- `summary`: the first sentence of the class's Javadoc comment, as plain text with tags and markup removed. An empty string when there is none.

What the class contains:

```json
"fields": [
  {
    "name": "repository",
    "type": "ActionRepository",
    "kind": "dependency",
    "visibility": "private",
    "static": false,
    "final": true,
    "annotations": [],
    "status": "unchanged"
  }
],
"methods": [
  {
    "name": "charge",
    "signature": "charge(Order order, RetryPolicy retry): Receipt",
    "kind": "operation",
    "visibility": "public",
    "static": false,
    "constructor": false,
    "abstract": false,
    "annotations": ["Transactional"],
    "line": 42,
    "lines": 18,
    "callsSelf": ["validate"],
    "callsSelfInLoop": ["validate"],
    "complexity": { "branches": 14, "nesting": 3, "loopDepth": 2 },
    "complexityBefore": { "branches": 6, "nesting": 2, "loopDepth": 1 },
    "source": "    @Transactional\n    public Receipt charge(Order order, RetryPolicy retry) {\n ...",
    "sourceBefore": "    @Transactional\n    public Receipt charge(Order order, RetryPolicy retry) {\n ...",
    "status": "changed"
  }
]
```

- A field's `type` and a method's `signature` are written as they appear in the source, with whitespace normalised.
- `visibility` is `public`, `protected`, `private` or `package`.
- A constructor has `constructor: true`, the class name as `name`, and no return type in its signature.
- `line` is the 1-based line where the method starts and `lines` its length, at head, or at base for a removed method.
- A method's `status` compares base and head. Methods are matched by name and parameter types. `changed` means the method's text differs. In a single-commit file every method is `unchanged`.
- `summary` on a method is the first sentence of its Javadoc comment, cleaned the same way as a class summary. When there is no Javadoc summary, the text of `@Operation(summary = "...")` (a string literal, or literals joined with `+`), trimmed, is used instead. An empty string when there is neither.
- `trigger` is present on a front-end entry point and says what sets it off: `{ "kind": "route", "name": "/actions/:id" }`. See "TypeScript and Vue".
- `request` is present on a front-end method that sends an HTTP request: `{ "verb": "POST", "path": "/api/actions/{id}/execute" }`, the same shape as `http`. See "TypeScript and Vue".
- `http` is present on a method that carries a Spring mapping annotation (`GetMapping`, `PostMapping`, `PutMapping`, `DeleteMapping`, `PatchMapping`, `RequestMapping`): `{ "verb": "POST", "path": "/api/actions/{id}/execute" }`. The path is the class-level `RequestMapping` path followed by the method's own, joined with single slashes. The verb is `ANY` for a `RequestMapping` that names no method. A path that is not a plain string literal is written as it appears in the source.
- `callsSelf` on a method lists the other methods of the same class that its body calls, by name, each once, in source order (an unqualified call such as `validate(x)` or a call on `this`, where the name is a method of the class). Empty when there are none. Together with `from` on links it lets a reader walk a call stack through private helpers.
- `callsSelfInLoop` on a method lists the names of `callsSelf` that the body calls at least once inside a loop body (see "Complexity" below for what a loop body is), in the same order. Empty when there are none.
- `complexity` on a method is how complex its body is, at head, or at base for a removed method: `{ "branches": 6, "nesting": 2, "loopDepth": 1 }`. The rules are under "Complexity" below. A method without a body has all three at 0.
- `complexityBefore` is present on a `changed` method only, and gives the same three numbers at base, so that a reader can show "branches 6 → 14". It is present even when the numbers did not change. An added method has no base, and a removed one carries its base values in `complexity`.
- `source` is the method's lines as written (not whitespace-normalised, lines joined with `\n`, without a trailing line break), at head, or at base for a removed method: the `lines` lines from `line`. `sourceBefore` is the same at base, on a `changed` method only. By default only methods that are `added`, `changed` or `removed` carry them; `shape` writes them on every method with `--source all`, and on none with `--source none`. A method whose lines are empty carries neither. A Java method's lines start at its first annotation; a Rust or TypeScript method's at its first keyword, after its doc comment. A Vue component's `setup` (and a front end's `main`) is gathered from several statements, so its `source` is the lines of those statements, in order, without the functions, hooks and macros between them (its `line` and `lines` still give the whole script block).
- `touched` and `stack` say what the branch does to the call stack under a method; see "Call stacks" below.
- Methods of nested types are not listed.
- `annotations` on a field or a method are the simple names of its annotations, without `@`, in source order.
- A field's `status` compares base and head, matching fields by name. `changed` means its type, modifiers or annotations differ.

Each member has a `kind`, so that a reader can tell members apart without knowing Java conventions. The first rule that matches wins.

Field kinds:

| kind | rule |
|---|---|
| `constant` | `static` and `final` |
| `dependency` | not static, and its type names a class of the project that is not a plain data class (its role is not DTO, Entity or empty with type `record` or `enum`), or it carries an injection annotation such as `Autowired`, `Inject`, `Value` or `Resource` |
| `component` | a record component |
| `state` | anything else |

The TypeScript reader sets its own field kinds (see "TypeScript and Vue"), including `event` for an event a Vue component emits.

Method kinds:

| kind | rule |
|---|---|
| `constructor` | a constructor |
| `endpoint` | carries an annotation listed as an entry point in `data/member-kinds.toml`, such as `GetMapping`, `PostMapping`, `EventListener`, `Scheduled` or `Bean` |
| `accessor` | named `getX`, `isX` or `setX` for a field `x` of the class, or a method of a record with the name of a component |
| `override` | carries `Override` |
| `factory` | static, and returns the declaring class |
| `helper` | `private` |
| `operation` | anything else |

## Links

```json
{
  "from": "cls:com.btlr.a.Foo",
  "to": "cls:com.btlr.b.Bar",
  "kind": "depends",
  "relations": ["holds", "calls"],
  "calls": [
    { "method": "record", "status": "added", "from": ["createIssue", "updateIssue"] },
    { "method": "findRecent", "status": "unchanged", "from": ["listActions"] }
  ],
  "status": "added"
}
```

- `kind` is `depends` for a class that depends on another class, and `uses` for a class that uses a library (see "Libraries used"). A `uses` link has no `relations` and no `calls`.
- `status` is `unchanged`, `added` or `removed`. A link is never `changed`.
- `relations` says why the link exists. It is present on `depends` links, never empty, and lists each relation once, in the order below. It describes the link at head, or at base for a removed link.

| relation | meaning: `from` ... `to` |
|---|---|
| `extends` | extends it (a class its superclass, an interface its parent interface) |
| `implements` | implements it |
| `holds` | has a field of that type, including as a type argument such as `List<Bar>` |
| `takes` | has a method or constructor parameter of that type |
| `returns` | has a method that returns that type |
| `throws` | declares it in a `throws` clause |
| `calls` | calls one of its methods: on a field, parameter or local variable declared with that type, or statically on the class |
| `requests` | sends an HTTP request that one of its methods serves (a front-end class to a back-end controller; see "TypeScript and Vue") |
| `creates` | calls `new` on it |
| `renders` | shows it in its template (a Vue component using another one) |
| `annotated` | is annotated with it, on the type or on a member |
| `references` | mentions it in code in some other way, such as a local variable, a static call or a cast |

Relations are read from the syntax, without resolving types. `extends`, `implements`, `holds`, `takes`, `returns` and `throws` are reliable. `calls`, `creates` and `references` are approximate: a call is only seen when the receiver is a field, a parameter or a local variable with a declared type, or a class name. Calls on the result of another call, and on variables declared with `var`, are missed.

`calls` on a link lists the methods of `to` that `from` calls, each once, in order of first appearance at head, followed by the ones called only at base. It is present, and not empty, exactly when `relations` contains `calls` or `requests`; for `requests` it lists the back-end methods that serve the requests, with the front-end methods that send them in `from`, so that a call stack can go on from the front end into the back end. A method's `status` is `added` when only head calls it, `removed` when only base does, and `unchanged` otherwise.

`from` on a called method lists the methods of the `from` class whose body makes that call, by name, each once, in source order, at head (at base for a removed call). A constructor is listed under the class name. A call made outside any method, such as in a field initialiser, is not listed, so `from` can be empty. With it a reader can walk a call stack: from a method, to the methods it calls on other classes, and on from there.

`inLoop` on a called method lists the methods of `from` that make that call at least once inside a loop body, in the same order, from the same side (head, or base for a removed call). Empty when none does. A call made both in and out of a loop by the same method counts as in a loop.

Together these separate two things that `holds` alone cannot: a class that another one keeps as data (it holds it, and never calls it or only reads it), and a class it relies on to do work (it calls it).

Links between packages are not stored. The viewer derives them from the class links, for whichever packages are on screen: package A links to package B when a class anywhere below A links to a class anywhere below B. Such a link is `added` when every class link behind it is `added`, `removed` when every one is `removed`, and `unchanged` otherwise.

## The model

A repository may state its functional model in TLA+, in the `.tla` files of `model/tla/` and of the folders below it, with the `.cfg` files that TLC runs, read at each commit like the code. A **variable** is something the system keeps, and a **part** is what a variable is made of, with its fields. An **action** is one of the only ways the variables change. A **state function** is computed from the variables and not kept. An **invariant** must hold in every state the actions can reach. What must happen sooner or later is of the kind **eventually**: no single moment breaks it. An **assumption** is what the model takes for granted about the outside. There may be several models, such as a back end's and the small state of its front end.

| kind | id | extra fields |
|---|---|---|
| `model` | `model:<name>` | `sentence` |
| `variable` | `variable:<module>/<name>` | `code`, `heldParts` when it holds some, `served` and `readers` when it is served |
| `part` | `part:<module>/<name>` | `code`, `fields` |
| `action` | `action:<module>/<name>` | `code`, and when it has them `precondition`, `area`, `inSteps`, `oneStepReason`, `actors` |
| `stateFunction` | `stateFunction:<module>/<name>` | `code`, `served` and `readers` when it is served |
| `invariant` | `invariant:<module>/<name>` | `statedBy`, `code` when it has some |
| `eventually` | `eventually:<module>/<name>` | `statedBy`, `code` when it has some, `keptByRuns`, `brokenByRuns` |
| `assumption` | `assumption:<module>/<name>`, or its sentence when it has no name | `name`, `code` and `testedBy` when it has them |

`<module>` is the TLA+ module the element is written in. A model is a module directly in `model/tla/` that has variables, declared in it or in a module it extends, directly or through another; every other module holds what belongs to the models that extend it. So a model may be one file, or one file that extends those of the folders `state`, `computed`, `actions` and `invariants`. The folder `runs` is in no model: it holds the modules TLC starts on and what TLC writes out. The folder `actions_in_steps` is in none either (see "Actions in steps"). A `.cfg` file, in whatever folder, is a run of the module whose name starts its own, and may name what the modules of `runs` that extend that module define.

All but `model` also have `models`, the ids of the models the element belongs to: several for a shared definition, which is one node, the model that defines it first and then the others by name; and `sentence`, the comment above it. All have a `name`, but for some of the `assumption` nodes. In a model written in TLA+ every one of these nodes has `place`, all but `model` have `section`, and all but `model` and `assumption` have `cover`:

- `cover` is how far the element is verified, by the first of these that fits: `checked` (TLC tries to break it in every state it reaches), `computed` (TLC works it out, nothing judges the result), `tested` (a Rust test checks it against the code: it is an invariant that a test states, or something such an invariant is built from) or `declared` (only written down). Only a `.cfg` file that lists an invariant and is not marked `@expected_to_fail` counts, and what it replaces by `Name <- Other` is neither checked nor computed by it. `checked` is: an invariant such a file lists; an action of the steps it takes; every variable of its model, every part those hold and every part such an invariant or action names; and a state function that such an invariant or action reaches through the definitions it names, without passing through one marked `@computed_only` or `@checking`. `computed` is anything else the run evaluates. A run of a module of `actions_in_steps` is not one of the model: it only makes `checked` the `eventually` it lists;
- `definition` is the body of the definition on one line, without its comments. A variable has none, nor has an element that is only declared, as a constant operator;
- `place` is the `file` and the `line` it is written at;
- `section` is the part of the model it stands in: `file`, the name of its file without `.tla`, and `folder`, the path of the folder of that file from `model/tla/`, absent when the file is directly there.

Two marks say how the program around the model reaches it. A model written in `model.toml` has neither.

- `actors`, on an action, are who does it: the names of declared actors, one `@actor <name>` line for each, in the order they are declared. Absent when the model does not say, and a name that is not declared is left out and reported;
- `served`, on a variable or a state function, is `true` when a person or a service may read it (`@served <name> [<name> ...]`), and absent otherwise;
- `readers`, on what is served, are who reads it: the names of declared actors of the kind `person` or `service`, those after `@served` with spaces between them, in the order they are declared. Two `@served` lines on one element give the readers of both. A name that is not declared, or that is the program's, is left out and reported; `readers` is absent when no other is left.

The actors are declared in one module, `model/tla/actors/Actors.tla`, for all the models of the repository. A comment line of it declares each: the mark that says its kind, its name (one word of letters, digits and `_`) and a sentence saying what it is, which may go on over the next lines.

```
\* @person librarian   Lends books and sets the lending rule.
\* @service self_checkout   The kiosk that lends a book when nobody is at the desk.
\* @program clock   Ends old loans each day.
```

```json
"actors": [ { "name": "librarian", "kind": "person", "sentence": "Lends books and sets the lending rule.", "place": { "file": "model/tla/actors/Actors.tla", "line": 4 } } ]
```

`actors` stands on the graph, beside `nodes`, in the order of the declarations, and is absent when none is declared. `kind` is `person` (a human, through a page), `service` (another system, which calls the API) or `program` (the program the model describes). In a comparison of two commits the actors are those of the head; an element whose actors or readers only changed their order is `unchanged`.

```json
"cover": "checked", "definition": "Sum(payments)", "place": { "file": "model/tla/computed/Amounts.tla", "line": 63 }, "section": { "folder": "computed", "file": "Amounts" }
"fields": [ { "name": "customers", "set": "SUBSET Customer", "heldParts": [ { "part": "part:Till/Customer", "multiplicity": "many" } ] } ]
```

`set` is the set the values of a field are from, as the file writes it. `heldParts` are the parts that set names, each once and absent when it names none; those of a variable are the parts named by the sets it is said to be in (`variable \in Set` or `variable \subseteq Set`, at the start, in a step or in an invariant), usually one, its root part. A set that a definition other than a part stands for is not followed. `multiplicity` is how many of the part one value holds:

- `many`: inside `SUBSET`, `Seq(...)` or `[... -> ...]`, or after `\subseteq`;
- `optional`: beside `{None}`, as in `Part \cup {None}`; the name `None` is what stands for something absent;
- `one`: otherwise, also when an operator the reader does not know stands around the part.

```json
"fields": [ { "name": "appliesTo", "set": "Texts \\cup {AllLines}", "references": [
  { "part": "part:Floor/Line", "field": "key", "optional": true, "otherAllowedValue": "AllLines", "invariant": "invariant:Floor/ChecksApplyToExistingLines" } ] } ]
```

`references` are the parts whose name, key or identifier the field holds, absent when there is none. A reference is only read from an invariant that says that its target exists: one whose body, after an optional guard `Guard =>`, is one of these two, alone or as a member of a conjunction. `HolderSet` and `TargetSet` are a field of a variable, a variable that is a collection of a part, or a state function without parameters whose members are followed; each of them also inside `Members(...)`:

```
\A holder \in HolderSet : \E target \in TargetSet : target.field = holder.field
{holder.field : holder \in HolderSet} \subseteq {target.field : target \in TargetSet}
```

- `part` and `field` are the part referred to and the field of it whose value is held;
- `optional` is `true` when the field may refer to nothing, else absent: `holder.field = None \/ \E ...` or `holder.field # None => \E ...` in the first, `\cup {None}` or `\cup {Constant}` at the end of the second;
- `otherAllowedValue` is that constant when it is not `None`, else absent;
- `everyTargetUsed` is `true` when the second is written with `=` in place of `\subseteq`, so that every target is also referred to, else absent;
- `invariant` is the id of the invariant. Two invariants that state the same reference give it twice.

The holder may go through a field that holds one part (`holder.inner.field`): the reference is then on the field of that inner part.

The members of a state function are followed when its body only flattens what the variables hold: a name of such a set, `set.field`, `Members(set)`, `UNION {set : member \in set}`, `{member : member \in set}`, `{member.field : member \in set}` or `{[field |-> member.field, ...] : member \in set}`. A field of a record written there is the field of the part it copies, and the reference is on that one. A filter, `\cup`, `IF` or a computed value is not followed: an invariant of one of the two shapes over such a set is reported as `invariantOverTwoParts`.

```json
"matches": [ {
  "ends": [
    { "variable": "variable:Floor/configuration", "part": "part:Floor/Line", "field": "mainLabel" },
    { "variable": "variable:Floor/syncedFloor", "part": "part:Floor/WorkItem", "field": "labels" } ],
  "comparisons": [ {
    "definition": "CarriedMainLabels", "place": { "file": "model/tla/Floor.tla", "line": 99 },
    "stateFunction": "stateFunction:Floor/CarriedMainLabels",
    "outermostStateFunctions": [ "stateFunction:Floor/StateOfStation" ] } ] } ]
```

`matches` stands on the graph, beside `nodes`, and is absent when there is none. A match is two fields whose values a state function compares, with `=`, `#`, `\in`, `\notin` or `\subseteq`, to find one part by what another holds. Unlike a reference, it says nothing of whether the target exists: the comparison may find nothing.

- `ends` are the two fields, always two and in no meaningful order. `variable` is the variable whose value the comparison reads the part from;
- `comparisons` are the places where the two are compared, at least one: `definition` and `place` say where the comparison is written, `stateFunction` is the state function nearest to it, and `outermostStateFunctions` those that no other state function on the way calls.

The values are followed from the variables through bound names, parameters, `LET`, `SelectSeq` and records built in place. A pair of fields that an invariant already states as a reference is not also a match, nor is a field compared to itself. The rule is written in full in `MODEL-IN-TLA.md`, "Matches between parts". The matches are those of the head, also in a comparison of two commits, and they do not enter the status of an element.

```json
"unfollowedComparisons": [ { "kind": "untracedSide", "definition": "PathContains", "place": { "file": "model/tla/Floor.tla", "line": 190 } } ]
```

`unfollowedComparisons` are the comparisons of state functions that may hide a match, absent when there is none. They are not faults and make no finding. `kind` is `untracedSide` when one side could not be followed to where its value comes from, and `unreadDefinition` when the whole body of the definition is written in a way the reader does not read.

```json
"code": [ { "reference": "src/till.rs::pay_in", "match": "member", "classes": ["cls:crate.till"] } ],
"statedBy": [ { "reference": "tests/till.rs::the_balance_is_never_negative", "match": "text" } ]
```

`code` says where the element is in the code: `reference` as the file writes it (`path::Item`, or `path` for a whole file), `classes` the class nodes it leads to (absent when there are none), and `match` what was found at the commit:

- `class`: a type that is a class node;
- `member`: a function, a constant or a field that a class node lists;
- `file`: a whole file, with its classes;
- `text`: a table or an index that a `.sql` file declares, or a name the file holds, of something the graph does not describe, such as a type alias or code in a file that is not read. It is the name that was seen, not its declaration. `classes` then holds the node of the file when it has that name, as for a TypeScript file that exports one class and is named after it;
- `noItem`: the file exists and does not hold the name;
- `noFile`: the file does not exist.

`statedBy` lists the tests that state an invariant or an `eventually`, and `testedBy` those that try a guard, or that see what an assumption excludes refused. Tests are not in the graph, so `match` is only ever `text`, `noItem` or `noFile`.

The links have a `status` and neither `relations` nor `calls`:

| kind | from | to |
|---|---|---|
| `changes` | action | variable |
| `holds` | variable, part | part named in the set of the variable or of a field |
| `reads` | state function, action, invariant, eventually | variable |
| `builtFrom` | invariant, state function, eventually | state function |
| `keptBy` | invariant | action that changes a variable the invariant reads |
| `implementedBy` | variable, part, action, state function, invariant, eventually, assumption | class, once for all the references that lead to it |

In TLA+ nobody writes these links but the last: they are read from the bodies of the definitions, `reads` and `changes` also through the definitions a body names, `builtFrom` only for the state functions it names itself.

The status of an element is `changed` when what the files say of it differs (its sentence, its body, its precondition, its guards, its fields, its references, its cover, the elements it is linked to) or when a reference leads elsewhere, for example to code that is gone. An element that only moves to another line, or whose file only moves to another folder, is `unchanged`; one that moves to another file has another id, and is `removed` and `added`. A change inside the code that implements it does not change the element: the class has its own status. A renamed element is `removed` and `added`, and so is an assumption written differently.

What the reader cannot classify in the TLA+ files of the head, it reports and never guesses. The rest of the model is read all the same:

```json
"modelFaults": [ { "kind": "unknownMark", "text": "the mark @cdoe does not exist", "place": { "file": "model/tla/Till.tla", "line": 8 } } ]
```

| `kind` | what it reports |
|---|---|
| `unknownMark` | a mark that does not exist, or that is not written as it must be |
| `misplacedMark` | a mark on something it says nothing of, or an actor declared outside `model/tla/actors/Actors.tla` |
| `wrongNameInMark` | a name after `@reads`, `@changes`, `@built_from` or `@covered_by` that stands for nothing, or for something of another kind |
| `missingCode` | code named above a definition that is not an element, and that does not exist (for an element, `match` says so) |
| `undefinedInvariant` | a name to check in a `.cfg` that no module defines |
| `unfollowedNext` | an alternative of `Next` that is not a definition named alone |
| `nameDefinedTwice` | two definitions of one name in the modules of one model |
| `changeOutsideNext` | a definition that changes a variable and is not an alternative of `Next` |
| `constantWithoutKind` | a constant operator without `@state_function`, `@action` or `@invariant` |
| `stepsWithoutAction` | a module of `actions_in_steps` that is not named `<Action>InSteps` after an action |
| `stepsWithoutGuard` | a module of `actions_in_steps` with no definition marked `@guard` |
| `actionWithoutActor` | an action without `@actor`, where actors are declared or another action of the model has one |
| `servedWithoutReader` | an `@served` with no name after it |
| `programAsReader` | an `@served` that names an actor of the kind `program`, which reads its own state without a route |
| `readerNamedTwice` | one `@served` line that names an actor several times: reported once for each such actor |
| `undeclaredActor` | an `@actor` or an `@served` that names no declared actor |
| `actorWithoutAction` | a declared actor that neither an `@actor` nor an `@served` names |
| `actorDeclaredTwice` | a second declaration of an actor; the first one is kept |
| `actorWithoutSentence` | an actor declared without a sentence |
| `noActorsModule` | an `@actor`, or an `@served` with a name, and no `model/tla/actors/Actors.tla`: reported once, at the first of them |
| `noModel` | a module that belongs to no model and defines something without `@checking`, or a `.cfg` that belongs to no module |
| `invariantOverTwoParts` | an invariant that compares a field of one part to a field of another and states no reference by it |
| `unreadText` | text at the top level of a module that is not read, such as an `INSTANCE` |

`modelFaults` is absent when there is none.

### Actions in steps

```json
"area": "SyncRuns",
"inSteps": {
  "guards": [ {
    "name": "NoSyncRunIsRunning", "sentence": "No sync run is running.", "definition": "RunningSyncRuns = {}",
    "realisation": "ownMechanism",
    "code": [ { "reference": "migrations/0005_sync_run.sql::sync_run_one_running", "match": "text" } ],
    "testedBy": [ { "reference": "tests/sync_run.rs::of_two_starts_one_is_refused", "match": "text" } ],
    "place": { "file": "model/tla/actions_in_steps/StartSyncRunInSteps.tla", "line": 24 } } ],
  "place": { "file": "model/tla/actions_in_steps/StartSyncRunInSteps.tla", "line": 1 } }
```

An action looks at the state and changes it in one instant; a program looks, and later acts. A module `<Action>InSteps` of the folder `actions_in_steps` writes the action that way. It is no model: its variables, its steps and its invariants are not in the graph, only its guards, with the action.

- `area` is the group of aggregates the action changes, from the name of its file, `actions/ActionsOn<Area>.tla`; absent in another file. Like `section`, it does not enter the status;
- `inSteps` is there when the action has such a module, with its `guards`: the conditions, marked `@guard`, that the acting step checks again;
- `realisation` is what the code has for a guard: `ownMechanism` when it has a `code`, `coveredByAssumption` when `coveredBy` names an assumption that has a `code`, `nothing` otherwise. A `code` that does not exist still counts here: its `match` says it is missing;
- `coveredBy` is `{ "assumption": <id>, "reason": <sentence> }`, absent when the guard names no assumption that exists;
- `oneStepReason` is why the action needs no steps (`@one_step`).

An action with neither `inSteps` nor `oneStepReason` is not reported: whether its condition reads a variable, and so needs one of them, is for the check script of the conventions.

### The HTTP contract

```json
"httpContract": {
  "routes": [
    { "method": "GET", "address": "/api/shed-rule", "element": "variable:ToolShed/shedRule" },
    { "method": "PUT", "address": "/api/shed-rule", "element": "action:ToolShed/ChangeLongestLoan" },
    { "method": "PUT", "address": "/api/shed-rule", "element": "action:ToolShed/CloseShed" },
    { "method": "GET", "address": "/api/tool-loans", "element": "variable:ToolShed/toolLoans", "joinedElements": [ "stateFunction:ToolShed/DueDays" ] },
    { "method": "GET", "address": "/api/tool-loans", "query": "only=late-tool-loans", "element": "stateFunction:ToolShed/LateToolLoans" } ],
  "elementsWithoutRoute": [ { "element": "action:ToolShed/ForgetWornTool", "reason": "doneByProgramOnly" } ],
  "faults": [ { "kind": "actionWithoutActor", "text": "LendTool has no @actor saying who does it", "place": { "file": "model/tla/ToolShed.tla", "line": 46 } } ],
  "warnings": [ { "kind": "sharedRoute", "text": "PUT /api/shed-rule: action ChangeLongestLoan and action CloseShed give the same route; the convention cannot tell them apart yet", "elements": [ "action:ToolShed/ChangeLongestLoan", "action:ToolShed/CloseShed" ] } ] }
```

`httpContract` stands on the graph, beside `nodes`, and is absent without a TLA+ model. No route is written in a model: each follows from what the model serves (`@served`) and from who does its actions (`@actor`). An `element` is the id of a node, which has the name and the rest; the node does not repeat its routes. Who reaches a route is on that node: the `readers` of what is served, the `actors` of an action. Every route has at least one person or service among them. In a comparison of two commits the contract is that of the head, and its routes have no status.

`routes` are in the order of their addresses, then of their queries (the routes without one first), then of the names of their methods. Two routes are the same only when their `method`, `address` and `query` are all equal. In an address and in a query, a name is in lower case with a hyphen between its words, and `{id}` stands for the id of one member of a collection. `query` is what follows the `?` of the address, absent when there is none:

| `method` | `address` | `query` | the element |
|---|---|---|---|
| `GET` | `/api/<name>` | | a served variable: one aggregate, or the list of a collection |
| `GET` | `/api/<name>/{id}` | | a served variable that is a collection |
| `GET` | `/api/<variable>` | `only=<name>` | a served state function that is a selection of one variable, which may itself not be served |
| `GET` | `/api/<name>` | | any other served state function that does not join a collection |
| `PUT` | `/api/<variable>` | | an action of a person or a service on a variable that is one aggregate |
| `PATCH` | `/api/<variable>/{id}` | | an action of one on a collection, that changes one member |
| `DELETE` | `/api/<variable>/{id}` | | an action of one on a collection, that removes one member |
| `POST` | `/api/<variable>` | | any other action of one on a collection: it adds a member, touches several at once, or is written in another way |

What a state function gives is read from the way its body is written, when it has no parameter. Parentheses around it are passed over; anything that is not written so, a `LET` included, is "any other":

- a selection gives values of one variable unchanged: `{x \in S : condition}` and `CHOOSE x \in S : condition`, where `S` is a collection or a selection of one; `IF condition THEN value ELSE None`, in either order of the branches, where `value` is a selection or the variable itself; or the name of a definition without parameters that is a selection;
- one record per member is `{[field |-> value, ...] : x \in V}`, where `V` is a collection. Such a state function has no route of its own: its fields join those of each member, and the two `GET` routes of `V` name it in `joinedElements`, the ids of the state functions that join, in the order of the files. The field is absent when there is none.

What an action does to a collection is read in the same way, with `m` or `key` a name that `\E` binds in the same definition: `V' = (V \ {m}) \cup {[m EXCEPT ...]}` and `V' = [V EXCEPT ![key]...]`, every replacement at the same key, change one member; `V' = V \ {m}` removes one. The definitions that the action names are read too, without what is passed to their parameters. An action that gives `V'` in several places does what all of them do, and is "any other" when they differ or when it uses `V'` in another way.

`elementsWithoutRoute` are the actions and the state functions that nobody reaches over HTTP, in the order of the files. A variable that is not served is not told. A served state function that joins a collection is not among them. The `reason` is `notServed` (a state function without `@served`) or `doneByProgramOnly` (an action whose actors are all of the kind `program`).

`faults` prevent the contract: with one, the routes are only those that could still be told. They are in the order of their places.

| `kind` | what it reports |
|---|---|
| `actionWithoutActor` | an action without `@actor`, even where the model names no actor at all |
| `markOutsideModels` | `@served` or `@actor` on something that is in no model |
| `variableWithoutAggregate` | a variable that is neither one aggregate nor a collection of aggregates of one kind |
| `actionNotOnOneVariable` | an action of a person or a service that changes no variable, or several |
| `joinsUnservedCollection` | a served state function that gives one record per member of a collection that is not served |
| `joinedForOtherReaders` | the same for a collection that is served, but not to every reader of the state function |
| `servedWithoutReader`, `programAsReader`, `readerNamedTwice`, `undeclaredActor`, `actorWithoutAction`, `actorDeclaredTwice`, `actorWithoutSentence`, `noActorsModule` | the same fault of `modelFaults` |
| `unknownMark`, `misplacedMark` | the same fault of `modelFaults`, when the mark is `@served`, `@actor`, `@person`, `@service` or `@program` |

`warnings` do not prevent it. They are in the order of the routes, and `elements` are the ids of the elements each is about.

| `kind` | what it reports |
|---|---|
| `sharedRoute` | two elements or more that give one method at one address with one query. The actions that change one member of the same collection share their `PATCH` by design, and give none: what is sent says which fields change |

`elementsWithoutRoute`, `faults` and `warnings` are each absent when there is none.

On an `eventually`, `keptByRuns` are the `.cfg` files that list it and are expected to pass, and `brokenByRuns` those marked `@expected_to_fail`, which show that it can be broken. An `assumption` with a `code` is enforced by it; the others are taken on trust.

### Processes

```json
"processes": [
  { "part": "part:RepairDesk/Repair", "field": "status",
    "statuses": ["waiting", "in_repair", "repaired", "given_up"],
    "steps": [
      { "action": "action:RepairDesk/TakeInTool", "kind": "creates", "from": [], "to": ["waiting"] },
      { "action": "action:RepairDesk/EndRepair", "kind": "moves", "from": ["in_repair"], "to": ["repaired", "given_up"] } ] } ]
```

A process is the life of a member of a kept collection through a status. `processes` stands on the graph, beside `nodes`; it is absent without a TLA+ model and empty when the model has no process. No mark says a process: it is read from the formulas. In a comparison of two commits the processes are those of the head, and they have no status.

- `part` and `field` are the status field: a field of a part whose set is an enumeration of at least two texts and nothing else, written in place or through a named definition. It is a process only when at least one action moves it;
- `statuses` are those texts, in the order the model writes them;
- `steps` are what the actions do to the field, in the order of the actions in the graph. One action has at most one step of each `kind`, `creates` first; the steps of an action of `actions_in_steps` are not told.

| `kind` | the action | `from` | `to` |
|---|---|---|---|
| `creates` | puts a new member of the part in a variable: any member of the set of the part, or a record written in place | empty | the statuses that the conditions leave to the new member |
| `moves` | puts in a variable a kept member with the field changed by `EXCEPT` | the statuses that the conditions on the member, or the set it is taken from, leave to it | the text it is given, or each text that a name given to it is bound over |

`from` and `to` are in the order of `statuses`. What the reader cannot follow never narrows them: with no condition it can read, or a new value it cannot tell, they hold every status. An action whose whole body is written in a way the reader does not read has no step. A step that the conditions leave no status for cannot happen and is not told.

### Without TLA+ files

A repository without any `.tla` file in `model/tla/` or below it may state its model in the file `model/model.toml`, which is not read otherwise. Its models have the names it gives them, in place of `<module>` in the ids. It has no parts, and its elements have neither `cover`, `definition` nor `place`; an invariant may have `tla`, the TLA+ operator that states the same thing. Its links are those it writes.

A file that breaks a rule of its format is refused as a whole. The graph then has `modelRefusal` and is otherwise complete:

```json
"modelRefusal": { "commit": "head", "reasons": ["`changes` of \"pay in\" names \"float\", which does not exist"] }
```

Refused at `head`, there is no model in the graph. Refused at `base` only, the model of the head is there with every status `unchanged`, since there is nothing to compare it with. The file is refused when it is not valid TOML; `format` is not 1; a key is unknown or missing (`precondition`, `stated_by` and `tla` may be missing); `model`, `changes`, `reads`, `built_from` or `kept_by` names something that does not exist or is of the wrong kind; two models, or two elements of one model, have the same name.

## Call stacks

A call stack is walked down from a method, one step at a time. The steps of a method are, in order: the methods of its own class it calls (`callsSelf`), then, for each link leaving its class in graph order, each called method whose `from` names it (a constructor by its class name), leaving out reads: calls on plain data (a class whose role is DTO or Entity, or of type `record` or `enum`), on an `accessor`, and, on a class without a role, on a method named `getX`, `isX` or `hasX`. A call on an interface goes to each class that extends or implements it at head and has a method of that name, when there is one. A step names a method by name: the first of that name still present, else the first removed one. `shape` works out two things with this walk (in `src/graph/stacks.rs`), so that every reader shows the same numbers:

- `touched` on a method is how many steps of the stack under it (itself included) the branch touches: 1 for the method when it is added, changed or removed, plus, for each step, 1 when the call is added or removed and the method it reaches is not itself counted (a call to an unchanged method, or to a method the graph does not list), plus that step's own `touched`. A method reached along two paths counts on each; a method already on the path above it is not walked again. Left out when 0. An entry point is touched by the branch when its `touched` is above 0.
- `stack` is present on each entry point (a method of kind `endpoint`, leaving out a removed one that another method of the same name replaces) and describes every method the walk reaches from it, each once (the entry point included):

```json
"stack": {
  "steps": 34,
  "heaviest": { "class": "cls:frontend.api.api", "method": "request", "path": ["cls:frontend.views.ActionDetail#save", "cls:frontend.api.api#request"] },
  "rise": 12,
  "mostRisen": { "class": "cls:frontend.composables.useAuth", "method": "extractOrganizations", "by": 4 }
}
```

- `steps`: how many methods the stack reaches.
- `heaviest`: the most complex of them (most branches, then deepest nesting, then deepest loops; the first met on a tie), with the path of steps that first reaches it, each `<class id>#<method>`; `null` when none has a branch.
- `rise`: the branches the branch added over the methods of the stack it adds, changes or removes (an added method counts all its branches, a changed one the difference with `complexityBefore`); negative when it took more away than it added.
- `mostRisen`: the method whose branches rose the most, and by how many; `null` when none rose.

"First met" follows a walk that takes the steps in order and goes down each before the next.

## Complexity

`complexity` on a method is counted from the tokens of its body, after comments and string literals are dropped, without a syntax tree. The same counter is meant to serve every language reader, each with its own table of words; the rules below are the Java ones.

`branches` counts the decision points:

- each `if`, `catch` and `case` label (a `case` with several values, such as `case A, B ->`, counts once; `default` does not count);
- each `&&` and `||`;
- each `?` of a conditional `a ? b : c` (a `?` in generics, such as `List<? extends T>`, does not count);
- each loop: `for`, `while` and `do` (the `while` that ends a `do` is the same loop).

A method without any decision has 0. The usual cyclomatic complexity starts at 1; 0 is used here so that a trivial method shows nothing.

`nesting` is the deepest nesting of control structures. Each body of `if`, `else`, `for`, `while`, `do`, `switch`, `try`, `catch`, `finally`, `synchronized`, and each lambda body, is one level, whether written in braces or as a single statement. The method body itself, plain blocks, anonymous class bodies and the arms of a `switch` are not levels. An `else if` is not a level of its own: an `if ... else if ... else` chain is as deep as one `if`. So a method with one `if` has 1, an `if` inside a loop 2.

`loopDepth` is the deepest loop inside a loop: 0 without a loop, 1 for a loop, 2 for a loop inside a loop. Besides the loop statements, the arguments of a call that runs them once per element count as a loop:

- `.forEach(...)`, `.forEachOrdered(...)` and `.removeIf(...)`, on any receiver;
- `.map(...)`, `.filter(...)`, `.flatMap(...)`, `.mapToInt(...)` (and `mapToLong`, `mapToDouble`, `mapToObj`), `.peek(...)`, `.anyMatch(...)`, `.allMatch(...)`, `.noneMatch(...)`, `.reduce(...)`, `.takeWhile(...)` and `.dropWhile(...)`, but only when the call chain before them holds `stream`, `parallelStream`, `Stream`, `IntStream`, `LongStream` or `DoubleStream`, as in `items.stream().filter(...)`. The same names on an `Optional` are not loops, and syntax alone cannot tell the two apart otherwise.

Such a call adds to `loopDepth` and makes the calls in its arguments "in a loop", but it adds no decision to `branches` and no level to `nesting` (the lambda inside it already is one).

A call is inside a loop body when it sits in the body of a loop statement or in the arguments of such a per-element call. The header of a loop is not its body: in `for (Item i : repo.findAll())` and `while (it.hasNext())` the calls in parentheses are not counted as in a loop, although a `while` condition does run on every turn.

Known limits:

- A stream whose chain the counter cannot see, such as one held in a variable (`Stream<Item> s = ...; s.map(...)`) or returned by a method of the project, does not count as a loop.
- A call through a method reference passed to a stream method counts as in a loop only when the reference is seen as a call (see "calls" above).
- The bodies of anonymous classes and local classes inside a method count as part of that method.
- Recursion is not a loop.

## Rust

A Rust repository maps onto the same nodes and links as follows (how `shape` finds the languages of a repository is under "Several languages").

**Packages are modules.** The package tree follows the module tree, read from the file paths below `src/`: `src/lib.rs` is the root package `crate`, `src/extract/mod.rs` and `src/extract.rs` are `crate.extract`, `src/extract/decl/calls.rs` is `crate.extract.decl.calls`. `src/main.rs` is the package `crate.main` when there is a `lib.rs` beside it, and the root otherwise; `src/bin/x.rs` is `crate.bin.x`. An inline `mod x { }` is a package of its own. A crate in a sub-folder of a workspace, such as `tools/gen/`, has the root package `tools.gen`. A package's `summary` is the first sentence of the module's `//!` doc.

**Classes are types.** A `struct` or `union` is a `class`, an `enum` an `enum`, a `trait` an `interface`. A struct with fields and no methods is a `record`: plain data, as a Java record. Struct fields are `fields` (a tuple struct's are named `0`, `1`, ...); enum variants are not listed. The methods of every `impl Type` and `impl Trait for Type` block go to the type, also when the block is in another file; an `impl` for a type from outside the project (`impl Display for String`) is left out. `lines` counts the lines of the type's declaration and its `impl` blocks, not the whole file, and a type is `changed` only when its own text (declaration and blocks) changed, not when another type of the same file did. `annotations` are the attribute names, without `#[...]`, leaving out `doc`, `derive`, `cfg`, lint and inlining attributes; the viewer shows them as `#[serde]`.

**Module classes hold free functions.** The graph has no function nodes, so the free functions, `const`s and `static`s of each module go to one class of type `module`, named after the module's last segment: `crate.extract` gets `cls:crate.extract.extract`, the root `crate` gets `cls:crate.crate`. Constants and statics are fields, `static`, and `final` unless `static mut`. A module without any of these has no module class.

**Members.**

- `signature` is written the Rust way: `count(path: &str) -> usize`, `parse(&self, path: &str) -> ParsedFile`.
- `visibility`: `pub` is `public`; a restricted `pub(crate)`, `pub(super)` or `pub(in path)` is `package`; no `pub` is `private`. Methods of an `impl Trait for Type` block are `public`.
- `static` is true for a function without a `self` receiver, and for every free function. `abstract` is true for a trait method without a default body. `constructor` is always false.
- `summary` is the first sentence of the `///` (or `/** */`) doc comment, with backticks and link brackets removed.
- Methods are matched by name and parameter types, and a method of an `impl Trait` block also by its trait, so `Display::fmt` and `Debug::fmt` stay apart.

Method kinds, first match wins:

| kind | rule |
|---|---|
| `endpoint` | `fn main` of a binary root; a `pub` free function of the library root (`lib.rs`); a free function of a binary root called directly from a `match` arm on a clap `#[derive(Subcommand)]` enum |
| `constructor` | an associated function named `new` |
| `accessor` | takes `self` and nothing else, and is named like a field `x` (or `x_mut`, `get_x`, `is_x`); or `set_x` for a field `x` |
| `override` | in an `impl Trait for Type` block |
| `factory` | an associated function named `from_*`, `with_*` or `default`, or that returns `Self` or the type |
| `helper` | private |
| `operation` | anything else |

Field kinds follow the table above: a struct field whose type names a trait or a project type that is not plain data is a `dependency`; a field of a `record` is a `component`.

`role` comes from `data/class-roles-rust.toml` instead of `data/class-roles.toml`: a `supertype` rule matches a trait the type derives or implements anywhere in the project, by its last name (`Parser`, `Error`, `Iterator`).

**Libraries** come from every `Cargo.toml`: `[dependencies]`, `[build-dependencies]` and their `[target.'...'.dependencies]` forms, not `[dev-dependencies]`. A library's id is `lib:<source>:<crate>`, where the source is `crates.io`, `git` or `path` and the crate is its real name (the `package = "..."` of a renamed one). `data/library-roles.toml` names Rust crates as `crates.io:<name>`. A path dependency on another crate of the repository (a workspace member) is no library: its classes are in the graph, and code that names it (`tiny_core::open()`) links to them.

**What is left out**, like Java's test tree: integration tests (`tests/`), examples, benches and build scripts (they are outside `src`), items marked `#[test]` or `#[cfg(test)]`, and a test module kept in its own file (`src/**/tests.rs` or `src/**/tests/`). Macro definitions and type aliases make no nodes.

**Links.** The reader resolves the names it reads through the module's `use` declarations (`crate::`, `self::`, `super::`, renames with `as`, the crate's own name as used from `main.rs`), the module's own items and its child modules. A name brought in by a glob (`use super::*`) is looked up among the classes of the globbed module. Standard names (`String`, `Vec`, `Option`, `HashMap`...) and paths into other crates make no link. A `use` alone makes no link: only the names actually used do. Relations:

- `holds`: a struct field's type, an enum variant's payload, a `const` or `static`'s type;
- `takes` and `returns`: parameter and return types;
- `implements`: `impl Trait for Type`, for a project trait; `extends`: a trait's supertraits;
- `creates`: a struct literal `Type { .. }` or a tuple constructor `Type(..)`;
- `calls`: see below; `references`: any other mention of a project type in code (a variant `Type::Variant`, a type in a `let`, a cast).

**Calls** are read from the syntax, like Java's:

- `self.method(..)` and `Self::function(..)`: the type's own methods (`callsSelf`, also for methods declared in another file);
- `self.field.method(..)`: on the declared type of the field, for fields of a struct declared in the same file;
- `variable.method(..)`: on the declared type of a parameter, a `let x: T`, a `let x = T::new(..)` (any `T::function(..)`, `T { .. }` or `T(..)`), or a closure parameter written with its type. `&`, `&mut`, `Box`, `Rc`, `Arc`, `RefCell` and the like are seen through;
- `Type::function(..)`, `module::function(..)` and `function(..)` for a function of the module or one brought in by `use`. A call to a free function is a call on its module class, so `main` calling `count` in `lib.rs` links `cls:crate.main.main` to `cls:crate.crate` with the method `count`;
- such a path passed as a value, as in `.map(Self::convert)` or `.map(helper)`;
- calls inside macro arguments, such as `format!("{}", self.name())`, which are read as code.

Missed: calls on the result of another call (`a.b().c()`, so also `x.as_ref().unwrap().go()`); on variables whose type is not written (`let x = f()`); on names bound by patterns (`let (a, b) = ..`, `if let Some(x) = ..`, `for x in ..`, `match` arms); on `self.a.b.c()` chains; on fields of a type declared in another file; through generic parameters (`T: Trait` calls go nowhere); and methods that a `#[derive]` adds (`Cli::parse()` from clap) have no method to land on. A call through a `dyn Trait` lands on the trait, as a call through a Java interface does.

**Complexity** uses the same counter with a Rust table:

- decisions: each `if` (also `if let` and a `match` guard), each `match` arm whose pattern is not a lone `_` (its `=>`), each `&&` and `||`, and each loop: `for`, `while` (also `while let`) and `loop`;
- levels: the bodies of `if`, `else`, `match`, the loops and each closure. A guard adds a decision but no level. A header runs to its `{`;
- a `&&` that is a double reference (`&&x`) and a `||` that is an empty closure (`|| x`) are no decisions: they count only right after an operand;
- `for` in `impl Trait for Type` and `for<'a>` is no loop;
- per-element calls: `.for_each(..)`, `.try_for_each(..)`, `.retain(..)` and `.sort_by(..)` (and the `sort_*_by*` forms) on any receiver; `.map(..)`, `.filter(..)`, `.filter_map(..)`, `.flat_map(..)`, `.find(..)`, `.find_map(..)`, `.position(..)`, `.any(..)`, `.all(..)`, `.fold(..)`, `.try_fold(..)`, `.reduce(..)`, `.scan(..)`, `.take_while(..)`, `.skip_while(..)`, `.map_while(..)`, `.inspect(..)`, `.partition(..)`, `.max_by_key(..)` (and `min_by_key`, `max_by`, `min_by`) when the chain before them holds `iter`, `into_iter`, `iter_mut`, `chars`, `char_indices`, `bytes`, `lines`, `split`, `split_whitespace`, `windows`, `chunks`, `keys`, `values`, `values_mut`, `drain` or `match_indices`. `Option::map` is no loop.

Known limits of the Rust complexity: a chain that starts from a range (`(0..n).map(..)`) or from a variable holding an iterator is not a loop; a leading `|` in a `match` arm (`| A => ..`) is read as a closure; `?` adds nothing (an early return is not counted as a decision, as in Java).

## Several languages

`shape` reads every language that has source files at the commit (Java: `.java` below `src/main/java`; Rust: `.rs` below `src`; TypeScript: `.ts`, `.vue` and `.js` below the `src` of a front end, see below), or only the one named with `--lang java|rust|typescript`. Each language is read and assembled on its own: names never resolve from one language to another. The only links between languages are the `requests` links from front-end methods to the back-end endpoints they call.

- With one language, the package tree is as described under "Package nodes": its root is the longest prefix shared by every class, with no parent.
- With several, each language makes its own tree, whose root is the longest prefix shared by the classes of that language (for btlr: `com.btlr` for the Java back end and `frontend` for the Vue front end), and every language root hangs on a common top, `pkg:` named `(root)`, whose status is rolled up over all classes. A language whose classes share no prefix hangs on the top directly.
- Ids cannot collide between languages in practice: Java and Rust trees are named after their packages and modules, and a front end after its folder (`frontend`). A class whose full name another language already uses is left out of the graph rather than merged with it.
- Libraries of every language are listed together, with ids that tell their source apart: `lib:<group>:<artifact>` (Maven), `lib:crates.io:<crate>` (Cargo), `lib:npm:<package>` (npm).

## Projects

A repository can hold several projects: a Java back end and a Vue front end, the crates of a Rust workspace, several Maven modules. A page shows one at a time, so every class node says which project it belongs to (`project`), and the graph lists the projects:

```json
"projects": [
  { "id": "backend", "path": "backend", "lang": "java", "classes": 142 },
  { "id": "frontend", "path": "frontend", "lang": "typescript", "classes": 35 }
]
```

- A class's project comes from its `file` (with `/` between folders) and its `lang`. `path` is the part of the file path before the language's source root, where it first starts a path segment: `src/main/java/` for Java, `src/` for Rust and TypeScript. So `backend/src/main/java/com/btlr/App.java` is in `backend`, `crates/core/src/lib.rs` in `crates/core`, and `src/main/java/com/btlr/App.java` in `""`. `path` is `""` when the source root is at the repository root or the file holds no source root; it has no trailing slash.
- `id` is `path` with `.` for `/` (`crates.core`), or the language name when `path` is empty (`java`, `rust`, `typescript`). When projects of two languages would get the same id (a Java and a TypeScript project both in `app/`), each gets `-<lang>` added: `app-java`, `app-typescript`. Ids are unique in the graph.
- `projects` has one entry per project with at least one class node in the graph (removed classes count), sorted by `id`. `classes` is its number of class nodes. A graph with one project still lists it.
- Packages and libraries have no project: a reader takes the packages of a project from its classes.

## Modules

A map draws the classes in boxes, the modules. Every class node says which package is its module (`module`, the package's id), so that the map, the counts and the exports all cut the code the same way.

- A class's module is the package right below the root of its language's tree: `com.btlr.action` for `com.btlr.action.api.ActionController`. A class that sits in the root itself has the root as its module.
- **An oversized module is drawn as its parts.** A module is oversized when it has at least 20 classes and holds more than half of the classes of its project, or more than a third while being at least twice the next largest module. Each of its sub-packages that holds a twelfth of the module's classes or more then becomes a module of its own; the classes right in the module and its smaller sub-packages stay in it. It needs at least two such sub-packages, or the module is left whole. The same is then asked of every module again, parts included, so a part that is still oversized is split in turn. In `shape` itself, `extract` holds 138 of 284 types, under half but nearly three times `graph`, the next largest (49): it is drawn as `extract::assemble` (15), `extract::java` (19), `extract::rust` (31), `extract::syntax` (19), `extract::typescript` (41), and `extract` for what is left (13, among them `contract`, too small to be a part).
- A map draws the parts of one module together, in a frame named after it (`extract`), and names each part inside it by its own name (`contract`, `java`).
- A project is judged on its own, so a large back end does not keep a front end's biggest module from being split. A graph without projects is judged per language.
- A reader names a part after the packages from the top module down: `extract::rust` in Rust, `extract.rust` elsewhere.
- The findings do not use this: a "loop between modules" is still between the packages right below the root (see "Findings").
- A graph written before classes named their module has no `module`; a reader then takes the package right below the root.

## TypeScript and Vue

**Where a front end is.** A front end is a folder with a `package.json` and a `src` folder. Its source files are the `.ts`, `.vue` and `.js` files below `src`, leaving out declaration files (`.d.ts`), tests (`.spec.*`, `.test.*`, and `test`, `tests` and `__tests__` folders), stories, `node_modules`, and Maven's `src/main` and `src/test` trees. Files outside `src` (`vite.config.ts`) are not read.

**Packages are folders.** The root package is named after the front end's folder, its path with `.` between the parts (`frontend`, `apps.web`), or `web` for a front end at the repository root. Each folder below `src` is a package: `frontend/src/components/epic/` is `frontend.components.epic`. Packages have no summary.

**Classes.**

- A `.vue` file is one class of type `component`, named after the file (`frontend.views.ActionDetail`). Its summary is the first `<!-- -->` comment before its blocks, or the JSDoc at the top of its script. `lines` is the whole file.
- A `.ts` file is one class holding its top-level functions and variables, named after the file (`frontend.stores.actions`), or after its folder for an `index.ts` (`frontend/src/api/index.ts` is `frontend.api.api`, as Rust's module classes are). Its type is `store` when it defines a Pinia store, `composable` when it exports a composable (a function named `useXxx`), and `module` otherwise. Its summary is the JSDoc at the very top of the file, or that of its store or composable. A file without any function or variable (only types) has no such class.
- A class, an interface, an enum, an object type alias (`type X = { ... }`, as an `interface`) and a union of strings (`type X = 'a' | 'b'`, as an `enum`) declared in a `.ts` file are classes of their own, in the file's package (`frontend.types.ActionSummary`). Other type aliases make no class. Types declared inside a `.vue` file are not classes. When a type's full name is also taken by another file of its folder (its own class, or a type it declares, such as `ApiError` in both `api/index.ts` and `api/epic.ts`), the type is named after its file instead: the file's class followed by the type's name (`frontend.api.api.ApiError`, `frontend.api.epic.ApiError`), still in the folder's package and still called `ApiError`. Every other type keeps its plain name. (Java still keeps the first file, by path, when two declare the same class.)
- `lines` of a `.ts` file's class counts the lines of its own items, and its status changes only when one of them changed, as for Rust.

**A store** (`defineStore('id', () => { ... })`): the functions declared in the setup function are methods, its `ref`, `computed` and other variables fields; what it returns is `public`, the rest `private`. With options (`defineStore('id', { state, getters, actions })`): the keys of `state` are fields, `getters` are methods of kind `accessor` and `actions` methods, all `public`.

**A composable** (`export function useThing() { ... }`) stays in its file's class rather than making a class of its own: the composable is a method, and so is every function declared inside it, while its variables are fields. What it returns (`return { open, toggle }`) is `public`, including module functions it hands out. Code that destructures it (`const { toggle } = useThing()`) then calls those methods of the file's class.

**Members of a component** (`<script setup>`):

| member | becomes |
|---|---|
| a prop (`defineProps<{ id: string }>()`, `defineProps<Props>()` with a local interface, `defineProps({ id: String })`, `defineProps(['id'])`, `withDefaults(...)`, `defineModel()`) | a field of kind `component`, `public`, its type as written, ` (optional)` added for `id?:` |
| an emitted event (`defineEmits<{ (e: 'saved', id: string): void }>()`, `defineEmits<{ saved: [id: string] }>()`, `defineEmits(['saved'])`) | a field of kind `event`, `public`, named after the event, its payload as type |
| a store or a composable it uses (`const store = useActionsStore()`, `const { can } = usePermissions()`) | a field of kind `dependency`; a destructured composable is one field named after the composable, its type the names taken (`{ can }`) |
| `ref`, `reactive`, `computed`, `shallowRef`, `toRefs`, `inject`... | a field of kind `state`, its type the call (`ref<Stats>`, `computed`) |
| any other `const` | a field of kind `constant`; a `let`, of kind `state` |
| a function (`function save() {}`, `const save = async () => {}`) | a method |
| a lifecycle hook (`onMounted(() => {})`, and the other `onX` hooks) | a method named after the hook (`onMounted`, `onMounted 2` for a second one) |
| a watcher (`watch(() => props.id, (id) => {})`, `watchEffect(...)`) | a method named `watch <source>` (`watch props.id`) or `watchEffect` |
| the code that runs when the component is created: the top-level statements that are none of the above, including the bodies of `computed` | the method `setup`, of kind `constructor`; its `callsSelf` lists the hooks it registers, so a stack from `setup` goes on into `onMounted` |

A component's members are `private`, except props, emits and what `defineExpose({ ... })` exposes, which are `public`.

The Options API (`export default { ... }` or `defineComponent({ ... })`) is read to the same level: `props` and `emits` as above, the keys `data()` returns as `state` fields, `computed` as methods of kind `accessor`, `methods` as methods, `watch` entries as `watch <key>` methods, the lifecycle options (`mounted`, `created`...) as hook methods, and `setup()` like a composable. `setup` then holds the body of `data()`, and `this.x()` is a call to the component's own method `x`.

**Members of a `.ts` file**: functions and `const f = (...) => ...` are methods, `public` when exported and `private` otherwise; variables are fields (`constant` for a `const`, `state` for `ref(...)`, `let` and the like, `dependency` for a store or composable). A class's members follow the class: properties and constructor parameter properties (`public status: number`) are fields, methods and getters methods, visibility from `public`/`private`/`protected`/`#name`, `public` by default. An interface's and an object type's properties are fields and its methods `abstract` methods.

`summary` on any member is the first sentence of its JSDoc (`/** */`), tags after the first `@` and backticks removed. A doc comment cut off from the declaration by a blank line is not its doc.

**Method kinds**, first match wins:

| kind | rule |
|---|---|
| `endpoint` | an entry point (below) |
| `constructor` | a class constructor, or a component's `setup` |
| `accessor` | a getter or setter, a Pinia getter, an Options API `computed` |
| `override` | a class method marked `override` |
| `factory` | a static class method that returns the class |
| `helper` | `private` |
| `operation` | anything else |

**Entry points.** The front end's entry points are user actions and the start of pages, not requests. Each carries `trigger`, whose `kind` says what sets it off and `name` how it is named:

| `trigger.kind` | the method | `trigger.name` |
|---|---|---|
| `route` | the `setup` of a component a route shows | the route's full path, children joined to their parent's (`/epic/:groupId/:epicIid`); several routes showing the same component are joined with `, ` |
| `event` | a function bound to an event of an HTML element in the template (`@click="save"`, `@submit.prevent="onSubmit(x)"`, `v-on:keyup.enter="..."`), or a handler written there (below) | the event without modifiers (`click`) |
| `emit` | the same, on an event of a child component (`<Card @saved="onSaved">`) | `saved on Card` |
| `hook` | a lifecycle hook, or a router guard (`router.beforeEach(...)`) | `onMounted`, `beforeEach` |
| `watch` | a watcher | the watched source (`props.id`) |
| `start` | `main`: the top-level code of the file that starts the application (`src/main.ts`, or a file that calls `createApp`) | the file name |

A handler that only names or calls a function of the component (`save`, `save(item)`, `() => save(item)`) makes that function the entry point. Any other handler (`store.toggle(g)`, `visible = false`, `flip(item)` with `flip` from a composable, `a(); b()`) is a method of its own, of kind `endpoint`: its `name` is the tag and the code as written, whitespace collapsed (`button: store.toggle(g)`), with ` #2`, ` #3`... for the same tag and code again; its `signature` is the attribute (`@click="store.toggle(g)"`), its `line` the line of the code in the `.vue` file, and its calls are read like those of the script (a store, a composable, a function of the component), as if it were the body of a function. A handler that only names something (`toggle`, `store.save`) calls it.

Routes are read from the file that calls `createRouter`: every list of objects with a `path` (`const routes = [...]`, `routes: [...]`), with `component: Imported` or `component: () => import('...')`, and nested `children`. A routed component gets the role `Page` when no rule gives it one, and a `module` whose methods send HTTP requests the role `API client`. Roles otherwise come from `data/class-roles-ts.toml` (by supertype and name ending).

**Links.** Names are resolved through the file's imports: `@/x` and other aliases from the front end's `tsconfig.json` (`compilerOptions.paths`; without one, `@/` stands for `src/`), relative paths, the extensions `.ts`, `.vue` and `.js`, and `index` files, and on through re-exports (`export * from`, `export { a } from`). An import names either a class of its own (a component, a class, an interface), a member of a file's class (a function, a store, a composable), or a whole file (`import * as api`). Packages from `node_modules` make no link. Every import of a project class is a `references` link, like a Java import; the other relations:

- `holds`: a type in a prop, a field or a property; `takes` and `returns`: parameter and return types; `extends` and `implements`: a class's and an interface's supertypes;
- `creates`: `new X(...)` on a project class;
- `renders`: a component used in the template (`<TaskCard>` or `<task-card>`, matched with the imports; `router-link`, `router-view`, `transition`, `component`, `slot` and other built-in tags are left out);
- `calls`: see below; `requests`: see "HTTP requests";
- `references`: any other mention of a project name in code, including names used in template expressions (`{{ }}`, `v-if`, `:prop`).

**Calls** are read from the syntax:

- `f()` for a function of the same class (`callsSelf`), or one brought in by an import (a call on its file's class);
- `x.m()` where `x` is a store (`const store = useXStore()`), a namespace import (`import * as api`; the member is followed through re-exports), a component held in a template ref (`const card = ref<InstanceType<typeof Card>>()`, called as `card.value?.save()`), or a class name (a static call);
- a name destructured from a composable or a store (`const { load } = useThing()`, `const { fetch } = store`): a call to the member it was handed out as (`flip: toggle` calls `toggle`); `auth.login()` on `const auth = useAuth()` likewise;
- `this.m()` in a class or an Options API component;
- calling a composable is a call to it (`usePermissions()` calls the method `usePermissions`); calling a store definition (`useXStore()`) only fetches the store and is no call.

Missed: calls on the result of another call (`useStore().load()`), on parameters and variables whose value the reader cannot follow (`const s = pickStore(); s.load()`), on names bound in loops and callbacks, inside the `${}` of template literals, through `mapActions`/`mapState` and global properties (`this.$router`), names a `v-for` binds in the template (`g` in a handler is not followed), and globally registered components.

**HTTP requests.** `request` on a method gives the verb and path of the first request its body sends:

- `fetch(url, { method })`, with `GET` when no method is given;
- `x.get(url)`, `x.post(url, ...)` (and `put`, `delete`, `patch`, `head`, `options`), `x(config)` and `x.request(config)` where `x` is `axios`, `ky` or `ofetch` imported from their package, or a client made from one (`axios.create({ baseURL: '/api' })`, also in another file), whose base URL is put before the path;
- a call to a request wrapper: a function of the project that sends a request to a path given as its first parameter (`request<T>(path, options)` building `` `${API_BASE}${path}` ``). The part of the URL before the parameter is put before the path, and the verb is read from a `method` in the call's options.

The path is read from a string, a template literal (each `` `${x}` `` right after a `/` is the path variable `{x}`, a top-level string constant such as `API_BASE` is put in, and anything else ends the path), `a + b` of such parts, or a local constant holding one (the first string in its value, so `query ? `/a?${query}` : '/a'` gives `/a`). The query string is left out. A wrapper itself carries no `request`.

A request is linked to the back-end method that serves it (a Spring `http`, see above) when the verb is the same (or the endpoint's is `ANY`) and the paths have the same shape once path variables are made alike and case is ignored: `/api/actions/{id}` and `/api/actions/${id}` both give `/api/actions/{}`. A request that two endpoints could serve, or none, is left unlinked. The link is a `depends` link with the relation `requests`; its `calls` list the served methods with the front-end methods in `from`.

**Complexity** uses the counter with a TypeScript table, after a light rewrite of the tokens: `=>` is a lambda arrow, so an arrow function's body is a level; `??` is a decision, like `||`; the `?` of `?.` and of an optional member or parameter (`x?: T`) is none, only the `?` of `a ? b : c` is; a line break that ends a statement written without `;` counts as one, so the body of `if (a) return b` ends with its line.

- decisions: each `if`, `catch` and `case` label, `&&`, `||`, `??`, `? :`, and each loop: `for` (also `for ... of` and `for ... in`), `while`, `do`;
- levels: the bodies of `if`, `else`, the loops, `switch`, `try`, `catch`, `finally`, and each arrow function or function expression inside the body;
- per-element calls: the arguments of `.forEach(...)`, `.map(...)`, `.filter(...)`, `.reduce(...)`, `.reduceRight(...)`, `.some(...)`, `.every(...)`, `.flatMap(...)`, `.find(...)`, `.findIndex(...)`, `.findLast(...)` and `.findLastIndex(...)` count as a loop on any receiver (JavaScript has no stream to look for), so a store or API call inside `.map(...)` is a call in a loop.

An `await` inside a loop is not flagged on its own; the call it waits for is, when the reader sees it.

## Libraries used

A `uses` link goes from a class to a library it uses: `{ "from": "cls:com.btlr.audit.AuditService", "to": "lib:org.projectlombok:lombok", "kind": "uses", "status": "added" }`. Its status follows the diff like any link: `added` when only head has it (a branch that starts using a library somewhere new), `removed` when only base has it. Like the links between packages, a package's libraries are not stored: a reader takes them from the classes below it.

Which library a class uses is read from what it names outside the project, matched with the libraries the build files declare. A name that matches no declared library makes no link; nothing is guessed.

- **Java**: the class's file's imports (static ones too). A Maven artifact does not say which packages it holds, so `data/java-libraries.toml` maps package prefixes to the libraries that bring them: `"org.springframework.web" = ["org.springframework:spring-web", "org.springframework.boot:spring-boot-starter-web"]`. The longest prefix an import starts with (on a `.` boundary) wins, and the first library of its list that a pom declares is the one linked; when none is declared, the import is linked to nothing, without falling back to a shorter prefix. The table lists the artifact that holds a package first, then the starters that pull it in. Packages that every Spring starter pulls in (`org.springframework.context`, `org.springframework.stereotype`, `org.springframework.boot`) are linked only when a pom names their own artifact or `spring-boot-starter`. All types of a file share its imports.
- **Rust**: the other crates a type's own code names (its declaration and its `impl` blocks): a path that starts with a name the module neither declares nor imports from the project (`serde_json::to_string`, `chrono::Utc`), and a name a `use` brought in from another crate (`#[derive(Serialize)]` after `use serde::Serialize`), each matched with the key of a dependency in a `Cargo.toml`, `-` read as `_` (a renamed dependency by its key, its library by its real name). `std`, `core` and `alloc` are no library. A crate imported with `::*` counts for every class of the module. A module's class (its free functions) is linked like a type.
- **TypeScript**: the packages a file imports by a bare specifier, read as a package name (`@vue-flow/core/dist/style` is `@vue-flow/core`, `vue` is `vue`), matched with the `dependencies` and `optionalDependencies` of a `package.json`. They go to the file's own class (its component, store, composable or module), not to the classes of the types it declares.

## Overlaps

```json
{
  "role": "HTTP client",
  "libraries": ["lib:com.squareup.okhttp3:okhttp", "lib:org.apache.httpcomponents:httpclient"],
  "usedIn": {
    "lib:com.squareup.okhttp3:okhttp": ["pkg:com.app.jobs", "pkg:com.app.web"],
    "lib:org.apache.httpcomponents:httpclient": ["pkg:com.app.legacy"]
  }
}
```

`usedIn` says, for each library of the overlap, the packages whose classes use it at head (see "Libraries used"), sorted; an empty list for a library that no class is seen to use.

`data/library-roles.toml` names npm packages as `npm:<name>` (`npm:axios`, `npm:@vue-flow/core`), from a `package.json`'s `dependencies` and `optionalDependencies`; like Cargo's `[dev-dependencies]`, `devDependencies` are left out.

Each entry names a job and the libraries present at head that do it. Only jobs done by two or more libraries are listed.

## Findings

`findings` lists the few things a reviewer of architecture and algorithms should look at first, most important first, at most ten. `shape` picks them out of the graph by the fixed rules below (in `src/graph/findings/`), so that the review page, a text report or a CI check all show the same list. The page leaves out what the findings say of what its Model tab does not draw: actions and state functions, but for the guards of the actions (`mockups/state-findings.js`). It shows those about invariants and `eventually`, which the Rules mode draws; a reference between two parts still counts as state. An empty list means nothing stood out; a file without `findings` was written before they existed.

```json
{
  "kind": "loopCall",
  "text": "The new GitLabWorkItemsEpicReader.listEpics() sends an HTTP request inside a loop: GitLabGraphQLClient.query().",
  "class": "cls:com.btlr.core.infrastructure.gitlab.GitLabWorkItemsEpicReader",
  "path": ["cls:com.btlr.epic.presentation.rest.EpicController#list", "cls:...#listEpics", "cls:...#query"],
  "evidence": [ { "text": "...", "class": "cls:...", "path": [] } ]
}
```

- `text` is one plain sentence, ready to show.
- `class` is the class to show on the map, and `path` the call-stack steps from an entry point down to the method the finding is about, each `<class id>#<method>` as in `heaviest.path` (see "Call stacks"), both ends included. Of the entry points whose stack reaches the method, the path comes from one the branch touches first, then from an HTTP endpoint, a page or a Rust entry point, then from a user action, and the shortest of those. `path` is absent when no entry point reaches the method, `class` when the finding is about no single class. For a call, the path ends with the step that makes the call followed by the method it calls.
- `evidence` lists what is behind the sentence, at most four lines (a fifth is counted in a last line, `and 3 more`), each with its own `class` and `path`. Absent when the sentence says it all.
- `kind` names the rule.

A **module** here is a package right below the root of a language's tree (`action` below `com.btlr`, `views` below `frontend`, `extract` below `crate`); the classes declared in the root itself form a module named after the root. Two modules of the same name in two languages are told apart by the last part of their root (`btlr.auth`, `frontend.auth`). Module A depends on module B when a class of A links to a class of B (any `depends` link); the `requests` links between languages are left out. "At base" counts the links that are not `added`, "at head" those that are not `removed`.

What concerns the model comes first in every graph: `modelRefused` (the model file is refused, with the reasons as evidence), `modelUnclassified` (the `modelFaults`, all of them as evidence, each with its file and line), `modelCodeMissing` (code and test references that lead nowhere at head, whether the branch broke them or not, those of guards and assumptions included), `guardWithoutMechanism` (guards whose `realisation` is `nothing`; in a comparison, only those of the actions the branch adds or changes) and `invariantWithoutTest` (invariants without `statedBy`; in a comparison, only those the branch adds or changes). The last three have an `element` in place of `class` and `path`: the id of the element of the model.

A comparison then gets what the branch changes, in this order:

| kind | rule |
|---|---|
| `cycle` | modules that depend on each other in a loop at head (a strongly connected set of two or more), when no loop at base held them all; the evidence names the arrows that are new |
| `request` | a front-end method whose request (to a path starting with `/`) no endpoint serves at head, when the method is added or changed or its `requests` call was removed; and an endpoint that a removed `requests` call reached and that no front-end request reaches any more. Only when the graph has a back end (a method with `http`) |
| `loopCall` | an HTTP request or a repository call made inside a loop body (`inLoop` on a call) that the branch adds, or that a method the branch adds makes; one finding per method that makes them, at most three, the rest as evidence of the third. A call is an HTTP request when it is a `requests` link, the called method has `request`, or the called class's role is `HTTP client` or `API client` or its name ends with `Client`; a repository call when the called class's role is `Repository` or its name ends with `Repository` |
| `heavier` | a `changed` method with three branches more than at base, a deeper loop, or two levels of nesting more; at most three, a new loop first, then by the branches it gained |
| `newHeavy` | methods the branch adds with eight branches or more, nesting four deep, or a loop in a loop, heaviest first |
| `entryPointsGone` | entry points the branch removes (below) |
| `newModule` | a module whose classes are all added, with the modules it is used from and its three most used classes |
| `moduleDependency` | two modules that both exist at base with no link between them, linked at head (leaving out pairs inside a `cycle` finding) |
| `overlap` | an overlap (see "Overlaps") where the branch adds one of the libraries or a `uses` link to one |
| `library` | a library the branch adds, and a module that existed at base and starts using a library it did not use (leaving out a library that half the modules of its language or more already used) |
| `entryPoints` | entry points the branch adds |
| `reshaped` | entry points removed and added again with the same name in the same class, or the same verb and path: their parameters changed |
| `loopInLoop` | calls the branch adds inside a loop to a method that loops itself (not on plain data, not to an accessor) |
| `moved` | a class that loses its link to another class and gains one to a class the branch adds, which links to that other class at head: it goes through the new class |

The entry points counted here are those the outside world sees: HTTP endpoints, pages (a `route` trigger), Rust entry points, and Java methods annotated `Scheduled`, `EventListener`, `KafkaListener`, `JmsListener` or `RabbitListener`; not the handlers inside a page.

A single commit (`base` is `null`) gets the standing facts instead: `cycle` (every loop between modules, each with its lightest arrows first, where it is easiest to cut), `loopCall` (every HTTP request or repository call made inside a loop, in one finding), `heaviest` (the method with most branches, eight or more, and the next two), `overlap` (every overlap), `request` (front-end requests no endpoint serves) and `loopInLoop` (every call inside a loop to a method that loops itself).

Known limits: the rules read only the graph, so they share its limits (calls missed by the readers are not seen in loops either); whether a call was already inside a loop at base is not known for a call that is not new, so a call moved into a loop inside a changed method is not reported; "HTTP client" and "repository" also go by class names.
