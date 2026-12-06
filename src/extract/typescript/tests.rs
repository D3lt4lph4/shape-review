//! Tests of the TypeScript reader on a small Vue front end: placement, the script reader, stores,
//! composables, classes and interfaces, the Options API, templates, import resolution, routes,
//! calls, HTTP requests, complexity, and the link from a request to a Java endpoint.

use super::*;
use crate::extract::assemble::roles::{ClassRoles, MemberKinds};
use crate::extract::contract::{Language, MethodDecl, Route, TypeDecl};
use crate::extract::java::assembly::JavaAssembly;
use crate::extract::syntax::cursor::TokenCursor;
use crate::extract::typescript::assembly::TsAssembly;
use crate::extract::{assemble, java, ClassInfo, LinkInfo, Snapshot, Unit};
use crate::model::{
    ClassType, Complexity, FieldKind, MethodKind, Relation, TriggerKind, Visibility,
};
use std::collections::BTreeSet;

const PACKAGE: &str = r#"{ "name": "web", "dependencies": { "vue": "^3", "pinia": "^2", "axios": "^1" }, "devDependencies": { "vite": "^5" } }"#;

const TSCONFIG: &str = r#"{
  // Paths
  "compilerOptions": { "baseUrl": ".", "paths": { "@/*": ["src/*"] }, },
}"#;

const MAIN: &str = "/** Starts the app. */\nimport { createApp } from 'vue'\nimport App from './App.vue'\nimport router from './router'\n\nconst app = createApp(App)\napp.use(router)\napp.mount('#app')\n";

const APP: &str = "<template><RouterView /></template>\n<script setup lang=\"ts\">\n</script>\n";

const ROUTER: &str = "/** Routes. */\nimport { createRouter, createWebHistory } from 'vue-router'\nimport TaskList from '@/views/TaskList.vue'\n\nconst routes = [\n  { path: '/', component: TaskList },\n  { path: '/admin', children: [\n    { path: 'legacy', component: () => import('@/views/Legacy.vue') },\n  ] },\n]\n\nconst router = createRouter({ history: createWebHistory(), routes })\n\nrouter.beforeEach((to) => {\n  if (to.meta.public) return true\n  return true\n})\n\nexport default router\n";

const HTTP: &str =
    "import axios from 'axios'\n\nexport const http = axios.create({ baseURL: '/api' })\n";

const TASKS_API: &str = "/**\n * Task requests.\n */\n\nimport { http } from './http'\nimport type { Task } from '@/types'\n\nconst BASE = '/api'\n\nasync function request<T>(path: string, options: RequestInit = {}): Promise<T> {\n  const url = `${BASE}${path}`\n  const response = await fetch(url, options)\n  return response.json()\n}\n\n/** Lists the tasks. */\nexport async function listTasks(): Promise<Task[]> {\n  return (await http.get('/tasks')).data\n}\n\nexport function saveTask(task: Task) {\n  return http.post(`/tasks/${task.id}`, task)\n}\n\nexport function removeTask(id: string) {\n  return request<void>(`/tasks/${id}`, { method: 'DELETE' })\n}\n\nexport function search(query: string) {\n  const path = query ? `/tasks?q=${query}` : '/tasks'\n  return request<Task[]>(path)\n}\n";

const TASK_STORE: &str = "/** Holds the tasks. */\nimport { defineStore } from 'pinia'\nimport { ref, computed } from 'vue'\nimport * as api from '@/api/tasks'\nimport type { Task } from '@/types'\n\nexport const useTaskStore = defineStore('tasks', () => {\n  const tasks = ref<Task[]>([])\n  const count = computed(() => tasks.value.length)\n\n  async function fetchTasks() {\n    tasks.value = await api.listTasks()\n  }\n\n  async function saveAll() {\n    for (const t of tasks.value) {\n      await api.saveTask(t)\n    }\n    await fetchTasks()\n  }\n\n  function secret() {}\n\n  return { tasks, count, fetchTasks, saveAll }\n})\n";

const USER_STORE: &str = "import { defineStore } from 'pinia'\n\nexport const useUserStore = defineStore('user', {\n  state: () => ({ name: '', admin: false }),\n  getters: {\n    initials: (state) => state.name.slice(0, 2),\n  },\n  actions: {\n    rename(name: string) { this.name = name },\n  },\n})\n";

const TOGGLE: &str = "import { ref } from 'vue'\n\n/** Opens and closes something. */\nexport function useToggle() {\n  const open = ref(false)\n  function toggle() {\n    open.value = !open.value\n  }\n  function hidden() {}\n  return { open, toggle, flip: toggle }\n}\n";

const TYPES_INDEX: &str = "export * from './task'\n";

const TYPES_TASK: &str = "/** A task. */\nexport interface Task {\n  id: string\n  title?: string\n  tags: Map<string, number>\n  done: boolean\n}\n\nexport type Status = 'open' | 'done'\n\nexport type Alias = string\n\nexport class TaskError extends Error {\n  constructor(message: string, public code: number) {\n    super(message)\n  }\n  static of(code: number): TaskError { return new TaskError('x', code) }\n  get label(): string { return this.message }\n  private hint() {}\n}\n";

const TASK_CARD: &str = "<!-- Shows one task. -->\n<template>\n  <div @click=\"select\">\n    <span v-if=\"open\">{{ task.title }}</span>\n    <button @click.stop=\"toggle()\">x</button>\n  </div>\n</template>\n\n<script setup lang=\"ts\">\nimport type { Task } from '@/types'\nimport { useToggle } from '@/composables/useToggle'\n\nconst props = defineProps<{ task: Task; compact?: boolean }>()\nconst emit = defineEmits<{ (e: 'selected', id: string): void; (e: 'closed'): void }>()\nconst { open, flip } = useToggle()\n\nfunction select() {\n  flip()\n  emit('selected', props.task.id)\n}\n\ndefineExpose({ select })\n</script>\n\n<style scoped>\n.x { color: red }\n</style>\n";

const TASK_LIST: &str = "<template>\n  <ul>\n    <task-card v-for=\"t in store.tasks\" :key=\"t.id\" :task=\"t\" @selected=\"onSelected\" />\n  </ul>\n  <button @click=\"store.saveAll()\">Save</button>\n</template>\n\n<script setup lang=\"ts\">\nimport { onMounted, watch, ref } from 'vue'\nimport TaskCard from '@/components/TaskCard.vue'\nimport { useTaskStore } from '@/stores/tasks'\nimport { removeTask } from '@/api/tasks'\n\nconst store = useTaskStore()\nconst card = ref<InstanceType<typeof TaskCard> | null>(null)\nconst LIMIT = 10\n\nonMounted(async () => {\n  await store.fetchTasks()\n})\n\nwatch(() => store.count, (n) => {\n  if (n > LIMIT) card.value?.select()\n})\n\nconst onSelected = async (id: string) => {\n  for (const t of store.tasks) {\n    if (t.id === id) await removeTask(id)\n  }\n}\n</script>\n";

const LEGACY: &str = "<template><p @click=\"go\">{{ label }}</p></template>\n<script lang=\"ts\">\nimport { defineComponent } from 'vue'\nexport default defineComponent({\n  props: { title: String, size: { type: Number, required: true } },\n  emits: ['done'],\n  data() { return { count: 0 } },\n  computed: {\n    label() { return this.title + this.count },\n  },\n  methods: {\n    go() { this.count++; this.finish() },\n    finish() { this.$emit('done') },\n  },\n  mounted() { this.go() },\n})\n</script>\n";

const JAVA: &str = "package com.x;\n@RestController\n@RequestMapping(\"/api/tasks\")\npublic class TaskController {\n  @GetMapping\n  public String list() { return null; }\n  @PostMapping(\"/{taskId}\")\n  public String save() { return null; }\n  @DeleteMapping(\"/{id}\")\n  public void remove() { }\n}\n";

/// The files of the test front end.
fn front_end() -> Vec<(&'static str, &'static str)> {
    vec![
        ("web/package.json", PACKAGE),
        ("web/tsconfig.json", TSCONFIG),
        ("web/src/main.ts", MAIN),
        ("web/src/App.vue", APP),
        ("web/src/router/index.ts", ROUTER),
        ("web/src/api/http.ts", HTTP),
        ("web/src/api/tasks.ts", TASKS_API),
        ("web/src/stores/tasks.ts", TASK_STORE),
        ("web/src/stores/user.ts", USER_STORE),
        ("web/src/composables/useToggle.ts", TOGGLE),
        ("web/src/types/index.ts", TYPES_INDEX),
        ("web/src/types/task.ts", TYPES_TASK),
        ("web/src/components/TaskCard.vue", TASK_CARD),
        ("web/src/components/TaskCard.spec.ts", "import x from 'y'\n"),
        ("web/src/views/TaskList.vue", TASK_LIST),
        ("web/src/views/Legacy.vue", LEGACY),
        ("web/src/env.d.ts", "declare const x: string\n"),
    ]
}

/// Reads the files the way a run does: build files, the export index, then every source file.
fn read(files: &[(&str, &str)]) -> (Project, Vec<Unit>, BTreeSet<String>) {
    let (_, project, units, libraries) = read_all(files);
    (project, units, libraries)
}

/// The same, with the reader and the export index it built.
fn read_all(files: &[(&str, &str)]) -> (TsExtractor, Project, Vec<Unit>, BTreeSet<String>) {
    let mut ts = TsExtractor::default();
    let mut project = Project {
        paths: files.iter().map(|(p, _)| p.to_string()).collect(),
        ..Project::default()
    };
    let mut libraries = BTreeSet::new();
    for (path, text) in files.iter().filter(|(p, _)| ts.is_build_file(p)) {
        let facts = ts.read_build_file(path, text).expect("valid build file");
        libraries.extend(facts.libraries);
        project.aliases.extend(facts.aliases);
    }
    let sources: Vec<(String, String)> = files
        .iter()
        .filter(|(p, _)| ts.is_source_file(p))
        .map(|(p, t)| (p.to_string(), t.to_string()))
        .collect();
    ts.index(&sources, &project);
    let units = sources
        .iter()
        .map(|(path, text)| Unit {
            path: path.clone(),
            blob: format!("blob-{path}"),
            parsed: ts.parse(path, text, &project),
        })
        .collect();
    (ts, project, units, libraries)
}

fn snapshot() -> Snapshot {
    let (_, units, libraries) = read(&front_end());
    let roles =
        ClassRoles::parse("[[rules]]\nsupertype = \"Error\"\nrole = \"Error\"\n").expect("valid");
    assemble(
        &TsAssembly,
        &units,
        libraries,
        &roles,
        &MemberKinds::default(),
    )
}

fn class<'a>(snap: &'a Snapshot, fqn: &str) -> &'a ClassInfo {
    snap.classes.get(fqn).unwrap_or_else(|| {
        panic!(
            "no class {fqn}: {:?}",
            snap.classes.keys().collect::<Vec<_>>()
        )
    })
}

fn method<'a>(snap: &'a Snapshot, fqn: &str, name: &str) -> &'a crate::extract::MethodDecl {
    class(snap, fqn)
        .methods
        .iter()
        .find(|m| m.name == name)
        .unwrap_or_else(|| panic!("no method {name} in {fqn}"))
}

fn field<'a>(snap: &'a Snapshot, fqn: &str, name: &str) -> &'a crate::model::Field {
    class(snap, fqn)
        .fields
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no field {name} in {fqn}"))
}

fn link<'a>(snap: &'a Snapshot, from: &str, to: &str) -> &'a LinkInfo {
    snap.links
        .get(&(from.to_string(), to.to_string()))
        .unwrap_or_else(|| panic!("no link {from} -> {to}"))
}

fn called(info: &LinkInfo) -> Vec<(String, Vec<String>, Vec<String>)> {
    info.calls
        .iter()
        .map(|c| (c.method.clone(), c.from.clone(), c.in_loop.clone()))
        .collect()
}

fn relations(info: &LinkInfo) -> Vec<Relation> {
    info.relations.iter().copied().collect()
}

#[test]
fn source_files_and_placement() {
    let ts = TsExtractor::default();
    assert!(ts.is_source_file("frontend/src/views/A.vue"));
    assert!(ts.is_source_file("src/api/index.ts"));
    for skipped in [
        "frontend/src/env.d.ts",
        "frontend/src/a.spec.ts",
        "frontend/src/test/setup.ts",
        "frontend/vite.config.ts",
        "backend/src/main/resources/static/app.js",
        "frontend/node_modules/x/src/a.ts",
    ] {
        assert!(!ts.is_source_file(skipped), "{skipped}");
    }
    let place = placement("frontend/src/components/epic/Graph.vue");
    assert_eq!(place.package, "frontend.components.epic");
    assert_eq!(place.fqn(), "frontend.components.epic.Graph");
    assert_eq!(
        placement("frontend/src/api/index.ts").fqn(),
        "frontend.api.api"
    );
    assert_eq!(placement("frontend/src/main.ts").fqn(), "frontend.main");
    assert_eq!(
        placement("src/utils/action-helpers.ts").fqn(),
        "web.utils.action_helpers"
    );
    assert_eq!(placement("apps/admin/src/App.vue").fqn(), "apps.admin.App");
}

#[test]
fn every_kind_of_file_makes_its_class() {
    let snap = snapshot();
    let kinds: Vec<(&str, ClassType)> = snap
        .classes
        .values()
        .map(|c| (c.fqn.as_str(), c.kind))
        .collect();
    let expect = [
        ("web.App", ClassType::Component),
        ("web.api.http", ClassType::Module),
        ("web.api.tasks", ClassType::Module),
        ("web.components.TaskCard", ClassType::Component),
        ("web.composables.useToggle", ClassType::Composable),
        ("web.main", ClassType::Module),
        ("web.router.router", ClassType::Module),
        ("web.stores.tasks", ClassType::Store),
        ("web.stores.user", ClassType::Store),
        ("web.types.Status", ClassType::Enum),
        ("web.types.Task", ClassType::Interface),
        ("web.types.TaskError", ClassType::Class),
        ("web.views.Legacy", ClassType::Component),
        ("web.views.TaskList", ClassType::Component),
    ];
    assert_eq!(kinds, expect);
    assert!(snap
        .classes
        .values()
        .all(|c| c.language == Language::TypeScript));
    // A type alias that is neither an object nor a union of strings makes no class.
    assert!(!snap.classes.contains_key("web.types.Alias"));
    assert_eq!(
        class(&snap, "web.components.TaskCard").summary,
        "Shows one task."
    );
    assert_eq!(class(&snap, "web.api.tasks").summary, "Task requests.");
    assert_eq!(class(&snap, "web.stores.tasks").summary, "Holds the tasks.");
    assert_eq!(
        method(&snap, "web.api.tasks", "listTasks").summary,
        "Lists the tasks."
    );
}

#[test]
fn component_members_have_their_kinds() {
    let snap = snapshot();
    let card = "web.components.TaskCard";
    assert_eq!(field(&snap, card, "task").kind, FieldKind::Component);
    assert_eq!(field(&snap, card, "task").type_name, "Task");
    assert_eq!(
        field(&snap, card, "compact").type_name,
        "boolean (optional)"
    );
    assert_eq!(field(&snap, card, "selected").kind, FieldKind::Event);
    assert_eq!(field(&snap, card, "selected").type_name, "id: string");
    assert_eq!(field(&snap, card, "closed").kind, FieldKind::Event);
    let toggle = field(&snap, card, "useToggle");
    assert_eq!(
        (toggle.kind, toggle.type_name.as_str()),
        (FieldKind::Dependency, "{ open, flip }")
    );
    let list = "web.views.TaskList";
    assert_eq!(field(&snap, list, "store").kind, FieldKind::Dependency);
    assert_eq!(field(&snap, list, "card").kind, FieldKind::State);
    assert_eq!(field(&snap, list, "LIMIT").kind, FieldKind::Constant);
    // Exposed members are public, the rest of a component is private.
    assert_eq!(method(&snap, card, "select").visibility, Visibility::Public);
    assert_eq!(
        method(&snap, list, "onSelected").visibility,
        Visibility::Private
    );
    // Props and emits are public.
    assert_eq!(field(&snap, card, "task").visibility, Visibility::Public);
}

#[test]
fn entry_points_are_routes_handlers_hooks_and_start() {
    let snap = snapshot();
    let trigger = |fqn: &str, name: &str| {
        let m = method(&snap, fqn, name);
        assert_eq!(m.kind, MethodKind::Endpoint, "{fqn}.{name}");
        let t = m.trigger.clone().expect("a trigger");
        (t.kind, t.name)
    };
    assert_eq!(
        trigger("web.views.TaskList", "setup"),
        (TriggerKind::Route, "/".into())
    );
    assert_eq!(
        trigger("web.views.Legacy", "setup"),
        (TriggerKind::Route, "/admin/legacy".into())
    );
    assert_eq!(class(&snap, "web.views.TaskList").role, "Page");
    assert_eq!(
        trigger("web.components.TaskCard", "select"),
        (TriggerKind::Event, "click".into())
    );
    assert_eq!(
        trigger("web.views.TaskList", "onSelected"),
        (TriggerKind::Emit, "selected on TaskCard".into())
    );
    assert_eq!(
        trigger("web.views.TaskList", "onMounted"),
        (TriggerKind::Hook, "onMounted".into())
    );
    assert_eq!(
        trigger("web.views.TaskList", "watch store.count"),
        (TriggerKind::Watch, "store.count".into())
    );
    assert_eq!(
        trigger("web.main", "main"),
        (TriggerKind::Start, "main.ts".into())
    );
    assert_eq!(
        trigger("web.router.router", "beforeEach"),
        (TriggerKind::Hook, "beforeEach".into())
    );
    assert_eq!(
        trigger("web.views.Legacy", "go"),
        (TriggerKind::Event, "click".into())
    );
    assert_eq!(
        trigger("web.views.Legacy", "mounted"),
        (TriggerKind::Hook, "mounted".into())
    );
    // A component that is not routed starts with `setup`, which registers its hooks.
    let setup = method(&snap, "web.components.TaskCard", "setup");
    assert_eq!(setup.kind, MethodKind::Constructor);
    assert_eq!(
        method(&snap, "web.views.TaskList", "setup").calls_self,
        ["onMounted"]
    );
}

#[test]
fn stores_composables_and_options_components() {
    let snap = snapshot();
    let store = "web.stores.tasks";
    assert_eq!(field(&snap, store, "tasks").type_name, "ref<Task[]>");
    assert_eq!(field(&snap, store, "count").kind, FieldKind::State);
    assert_eq!(
        method(&snap, store, "fetchTasks").visibility,
        Visibility::Public
    );
    assert_eq!(
        method(&snap, store, "secret").visibility,
        Visibility::Private
    );
    assert_eq!(method(&snap, store, "secret").kind, MethodKind::Helper);
    assert_eq!(method(&snap, store, "saveAll").calls_self, ["fetchTasks"]);
    let user = "web.stores.user";
    assert_eq!(field(&snap, user, "admin").kind, FieldKind::State);
    assert_eq!(method(&snap, user, "initials").kind, MethodKind::Accessor);
    assert_eq!(method(&snap, user, "rename").kind, MethodKind::Operation);
    let toggle = "web.composables.useToggle";
    assert_eq!(
        method(&snap, toggle, "toggle").visibility,
        Visibility::Public
    );
    assert_eq!(
        method(&snap, toggle, "hidden").visibility,
        Visibility::Private
    );
    assert_eq!(
        method(&snap, toggle, "useToggle").visibility,
        Visibility::Public
    );
    assert_eq!(field(&snap, toggle, "open").visibility, Visibility::Public);
    let legacy = "web.views.Legacy";
    assert_eq!(field(&snap, legacy, "title").kind, FieldKind::Component);
    assert_eq!(field(&snap, legacy, "size").type_name, "Number");
    assert_eq!(field(&snap, legacy, "done").kind, FieldKind::Event);
    assert_eq!(field(&snap, legacy, "count").kind, FieldKind::State);
    assert_eq!(method(&snap, legacy, "label").kind, MethodKind::Accessor);
    assert_eq!(method(&snap, legacy, "go").calls_self, ["finish"]);
    assert_eq!(method(&snap, legacy, "setup").calls_self, ["mounted"]);
}

#[test]
fn classes_and_interfaces() {
    let snap = snapshot();
    let task = class(&snap, "web.types.Task");
    let fields: Vec<(&str, &str)> = task
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.type_name.as_str()))
        .collect();
    assert_eq!(
        fields,
        [
            ("id", "string"),
            ("title", "string"),
            ("tags", "Map<string, number>"),
            ("done", "boolean")
        ]
    );
    assert_eq!(task.summary, "A task.");
    let error = "web.types.TaskError";
    assert_eq!(class(&snap, error).role, "Error");
    assert_eq!(field(&snap, error, "code").visibility, Visibility::Public);
    let ctor = method(&snap, error, "TaskError");
    assert!(ctor.constructor);
    assert_eq!(ctor.kind, MethodKind::Constructor);
    assert_eq!(method(&snap, error, "of").kind, MethodKind::Factory);
    assert_eq!(method(&snap, error, "label").kind, MethodKind::Accessor);
    assert_eq!(method(&snap, error, "hint").kind, MethodKind::Helper);
}

#[test]
fn imports_resolve_through_aliases_and_index_files() {
    let (ts, project, _, libraries) = read_all(&front_end());
    let resolver = exports::Resolver {
        project: &project,
        exports: &ts.exports,
    };
    use script::Imported;
    let from = "web/src/views/TaskList.vue";
    assert_eq!(
        resolver.resolve(from, "@/types", &Imported::Named("Task".into())),
        Some(exports::Target::Class("web.types.Task".into()))
    );
    assert_eq!(
        resolver.resolve(from, "../components/TaskCard.vue", &Imported::Default),
        Some(exports::Target::Class("web.components.TaskCard".into()))
    );
    assert_eq!(
        resolver.resolve(
            from,
            "@/stores/tasks",
            &Imported::Named("useTaskStore".into())
        ),
        Some(exports::Target::Member(
            "web.stores.tasks".into(),
            "useTaskStore".into()
        ))
    );
    assert_eq!(
        resolver.resolve(from, "vue", &Imported::Named("ref".into())),
        Some(exports::Target::External("vue".into()))
    );
    assert_eq!(
        resolver.resolve(from, "@vue-flow/core/dist/x", &Imported::Default),
        Some(exports::Target::External("@vue-flow/core".into()))
    );
    assert_eq!(
        exports::resolve_path(from, "@/router", &project).as_deref(),
        Some("web/src/router/index.ts")
    );
    // Libraries come from `dependencies`, not `devDependencies`.
    assert_eq!(
        libraries,
        ["npm:axios", "npm:pinia", "npm:vue"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    );
    // Without a tsconfig, `@/` still stands for the front end's `src/`.
    let bare = Project {
        aliases: Vec::new(),
        ..project.clone()
    };
    assert_eq!(
        exports::resolve_path(from, "@/router", &bare).as_deref(),
        Some("web/src/router/index.ts")
    );
}

#[test]
fn links_carry_calls_renders_and_types() {
    let snap = snapshot();
    let list = link(&snap, "web.views.TaskList", "web.stores.tasks");
    // The handler written in the template (`@click="store.saveAll()"`) calls the store too.
    assert_eq!(
        called(list),
        [
            (
                "fetchTasks".to_string(),
                vec!["onMounted".to_string()],
                vec![]
            ),
            (
                "saveAll".to_string(),
                vec!["button: store.saveAll()".to_string()],
                vec![]
            )
        ]
    );
    let card = link(&snap, "web.views.TaskList", "web.components.TaskCard");
    assert_eq!(
        relations(card),
        [Relation::Calls, Relation::Renders, Relation::References]
    );
    assert_eq!(called(card)[0].0, "select");
    // A call made in a loop is marked, through `await` and a module imported as a namespace.
    let store = link(&snap, "web.stores.tasks", "web.api.tasks");
    assert_eq!(
        called(store),
        [
            (
                "listTasks".to_string(),
                vec!["fetchTasks".to_string()],
                vec![]
            ),
            (
                "saveTask".to_string(),
                vec!["saveAll".to_string()],
                vec!["saveAll".to_string()]
            ),
        ]
    );
    let removal = link(&snap, "web.views.TaskList", "web.api.tasks");
    assert_eq!(called(removal)[0].2, ["onSelected"]);
    // A composable's destructured member, under the name it is handed out as.
    let toggle = link(
        &snap,
        "web.components.TaskCard",
        "web.composables.useToggle",
    );
    let calls = called(toggle);
    assert!(
        calls.contains(&("toggle".to_string(), vec!["select".to_string()], vec![])),
        "{calls:?}"
    );
    // Types used in props and parameters.
    assert!(link(&snap, "web.components.TaskCard", "web.types.Task")
        .relations
        .contains(&Relation::Holds));
    assert!(link(&snap, "web.api.tasks", "web.types.Task")
        .relations
        .contains(&Relation::Takes));
    let own = (
        "web.types.TaskError".to_string(),
        "web.types.TaskError".to_string(),
    );
    assert!(!snap.links.contains_key(&own), "no self link");
}

#[test]
fn http_requests_are_read_from_clients_fetch_and_wrappers() {
    let snap = snapshot();
    let request = |name: &str| {
        let http = method(&snap, "web.api.tasks", name)
            .request
            .clone()
            .expect("a request");
        format!("{} {}", http.verb, http.path)
    };
    assert_eq!(request("listTasks"), "GET /api/tasks");
    assert_eq!(request("saveTask"), "POST /api/tasks/{id}");
    assert_eq!(request("removeTask"), "DELETE /api/tasks/{id}");
    assert_eq!(request("search"), "GET /api/tasks");
    // The wrapper itself sends nothing of its own.
    assert!(method(&snap, "web.api.tasks", "request").request.is_none());
    assert_eq!(class(&snap, "web.api.tasks").role, "API client");
    assert_eq!(
        body::path_shape("/api/tasks/{id}/"),
        body::path_shape("/API/tasks/:taskId")
    );
}

#[test]
fn a_request_links_to_the_java_endpoint_that_serves_it() {
    let mut files = front_end();
    files.push(("backend/src/main/java/com/x/TaskController.java", JAVA));
    let (_, units, _) = read(&files);
    let mut whole = assemble(
        &TsAssembly,
        &units,
        BTreeSet::new(),
        &ClassRoles::default(),
        &MemberKinds::default(),
    );
    let java_units = [Unit {
        path: files.last().expect("java").0.to_string(),
        blob: "j".into(),
        parsed: java::parse_java(JAVA),
    }];
    let kinds = MemberKinds::parse("endpoint_annotations = [\"GetMapping\"]\n").expect("valid");
    let back = assemble(
        &JavaAssembly::without_libraries(),
        &java_units,
        BTreeSet::new(),
        &ClassRoles::default(),
        &kinds,
    );
    crate::extract::merge_snapshot(&mut whole, back);
    assembly::link_requests(&mut whole);
    let info = link(&whole, "web.api.tasks", "com.x.TaskController");
    assert_eq!(relations(info), [Relation::Requests]);
    assert_eq!(
        called(info),
        [
            (
                "list".to_string(),
                vec!["listTasks".to_string(), "search".to_string()],
                vec![]
            ),
            ("save".to_string(), vec!["saveTask".to_string()], vec![]),
            ("remove".to_string(), vec!["removeTask".to_string()], vec![]),
        ]
    );
}

fn complexity(body: &str) -> Complexity {
    let code = format!("function f() {body}");
    let lexed = lexer::lex(&code);
    let r = reader::TsReader::new(&code, &lexed.tokens);
    let stmts = script::read(&r, &[], 0, r.len());
    let script::Decl::Function { func, .. } = &stmts[0].decl else {
        panic!("a function")
    };
    let toks = body::gather(&r, &[func.body]);
    let names = Default::default();
    let ctx = body::Ctx {
        names: &names,
        own: &Default::default(),
        class: "",
        strings: &Default::default(),
        wrappers: &Default::default(),
        module_member: &|_, _| None,
    };
    body::scan(&code, &toks, &[], &ctx).complexity
}

fn cx(branches: usize, nesting: usize, loop_depth: usize) -> Complexity {
    Complexity {
        branches,
        nesting,
        loop_depth,
    }
}

#[test]
fn complexity_of_typescript_bodies() {
    // Optional chaining and optional members are no decisions; `??` and `? :` are.
    assert_eq!(
        complexity("{ const a = b?.c?.d; const e: { f?: string } = {}; }"),
        cx(0, 0, 0)
    );
    assert_eq!(complexity("{ return a ?? (b ? c : d) }"), cx(2, 0, 0));
    // Statements without semicolons end with their line.
    assert_eq!(
        complexity(
            "{\n  if (a) return 1\n  if (b) return 2\n  if (c)\n    return 3\n  return 4\n}"
        ),
        cx(3, 1, 0)
    );
    // Array iteration callbacks are loops, and arrow bodies are levels.
    assert_eq!(
        complexity("{ return xs.map((x) => x.ys.filter(y => { if (y) return true })) }"),
        cx(1, 3, 2)
    );
    assert_eq!(
        complexity("{ for (const x of xs) { while (x.next()) { } } }"),
        cx(2, 2, 2)
    );
    assert_eq!(
        complexity(
            "{ switch (k) { case 'a': return 1\n case 'b': return 2\n default: return 3 } }"
        ),
        cx(2, 1, 0)
    );
    assert_eq!(
        complexity("{ try { a() } catch (e) { b() } finally { c() } }"),
        cx(1, 1, 0)
    );
    // Generic calls and type assertions add nothing.
    assert_eq!(
        complexity("{ const x = ref<Map<string, number[]>>(new Map()) as Ref<T> }"),
        cx(0, 0, 0)
    );
}

#[test]
fn script_reader_cuts_statements_without_semicolons() {
    let code = "import a, { b as c, type D } from './x'\nimport * as ns from 'y'\nexport { c as e }\nexport * from './z'\nconst f = async <T,>(x: T): Promise<T> => x\nlet { g, h: i, ...rest } = obj\nexport default defineComponent({})\nfoo()\n  .bar()\n";
    let lexed = lexer::lex(code);
    let r = reader::TsReader::new(code, &lexed.tokens);
    let stmts = script::read(&r, &[], 0, r.len());
    let decls: Vec<&script::Decl> = stmts.iter().map(|s| &s.decl).collect();
    let script::Decl::Import(first) = decls[0] else {
        panic!("an import")
    };
    let names: Vec<(&str, &script::Imported, bool)> = first
        .iter()
        .map(|b| (b.local.as_str(), &b.imported, b.type_only))
        .collect();
    assert_eq!(names.len(), 3);
    assert_eq!(names[1], ("c", &script::Imported::Named("b".into()), false));
    assert!(names[2].2);
    assert!(
        matches!(decls[1], script::Decl::Import(b) if b[0].imported == script::Imported::Namespace)
    );
    assert!(
        matches!(decls[2], script::Decl::ExportNames(p) if p[0] == ("c".to_string(), "e".to_string()))
    );
    assert!(
        matches!(decls[3], script::Decl::ReExport(re) if re.names.is_none() && re.source == "./z")
    );
    let script::Decl::Var {
        names,
        init: Some((a, b)),
        ..
    } = decls[4]
    else {
        panic!("a variable")
    };
    assert_eq!(names[0].local, "f");
    let func = script::callable(&r, *a, *b).expect("an arrow function");
    assert!(func.is_async && !func.block);
    let script::Decl::Var { names, .. } = decls[5] else {
        panic!("a variable")
    };
    let bound: Vec<(&str, Option<&str>)> = names
        .iter()
        .map(|n| (n.local.as_str(), n.prop.as_deref()))
        .collect();
    assert_eq!(bound, [("g", Some("g")), ("i", Some("h")), ("rest", None)]);
    assert!(matches!(decls[6], script::Decl::DefaultExpr(_)));
    assert!(matches!(decls[7], script::Decl::Expr(_)));
    assert_eq!(decls.len(), 8, "the chained call continues its statement");
}

#[test]
fn routes_join_children_and_follow_lazy_imports() {
    let (_, units, _) = read(&front_end());
    let router = units
        .iter()
        .find(|u| u.path.ends_with("router/index.ts"))
        .expect("router");
    let routes: Vec<(&str, &str)> = router
        .parsed
        .routes
        .iter()
        .map(|r| (r.path.as_str(), r.component.as_str()))
        .collect();
    assert_eq!(
        routes,
        [
            ("/", "web::views::TaskList"),
            ("/admin/legacy", "web::views::Legacy")
        ]
    );
}

const FILTERS: &str = "<template>\n  <div>\n    <button v-for=\"g in groups\" @click=\"store.saveAll(g)\">{{ g }}</button>\n    <a @click=\"visible = false\">close</a>\n    <form @submit.prevent=\"flip(item)\"></form>\n    <button @click=\"close\">x</button>\n    <button @click=\"close\">y</button>\n    <a @click=\"visible = false\">again</a>\n    <TaskCard @selected=\"store.fetchTasks()\" />\n  </div>\n</template>\n<script setup lang=\"ts\">\nimport TaskCard from '@/components/TaskCard.vue'\nimport { useTaskStore } from '@/stores/tasks'\nimport { useToggle } from '@/composables/useToggle'\n\nconst store = useTaskStore()\nconst { flip } = useToggle()\nlet visible = true\nfunction close() {}\n</script>\n";

#[test]
fn handlers_written_in_the_template_are_entry_points_with_their_calls() {
    let mut files = front_end();
    files.push(("web/src/views/Filters.vue", FILTERS));
    let (_, units, libraries) = read(&files);
    let snap = assemble(
        &TsAssembly,
        &units,
        libraries,
        &ClassRoles::default(),
        &MemberKinds::default(),
    );
    let filters = "web.views.Filters";
    let entry = |name: &str| {
        let m = method(&snap, filters, name);
        assert_eq!(m.kind, MethodKind::Endpoint, "{name}");
        m.clone()
    };
    // A call on a store, named after the element and the code, with the line it is on.
    let save = entry("button: store.saveAll(g)");
    assert_eq!(
        save.trigger.as_ref().map(|t| t.name.as_str()),
        Some("click")
    );
    assert_eq!((save.line, save.lines), (3, 1));
    assert_eq!(save.signature, "@click=\"store.saveAll(g)\"");
    // An assignment calls nothing but is still something the user does; the same code twice
    // gets a number.
    assert!(entry("a: visible = false").calls_self.is_empty());
    assert_eq!(entry("a: visible = false #2").line, 8);
    // A function handed out by a composable, and an event of a child component.
    entry("form: flip(item)");
    let selected = entry("TaskCard: store.fetchTasks()");
    assert_eq!(
        selected.trigger.as_ref().map(|t| t.name.as_str()),
        Some("selected on TaskCard")
    );
    // A handler that only calls a function of the component keeps making it the entry point.
    assert_eq!(method(&snap, filters, "close").kind, MethodKind::Endpoint);
    assert!(class(&snap, filters)
        .methods
        .iter()
        .all(|m| !m.name.starts_with("button: close")));
    // Their calls are read like those of the script.
    let to_store = link(&snap, filters, "web.stores.tasks");
    let calls = called(to_store);
    assert!(calls.contains(&(
        "saveAll".to_string(),
        vec!["button: store.saveAll(g)".to_string()],
        vec![]
    )));
    assert!(calls.contains(&(
        "fetchTasks".to_string(),
        vec!["TaskCard: store.fetchTasks()".to_string()],
        vec![]
    )));
    let to_toggle = link(&snap, filters, "web.composables.useToggle");
    assert!(called(to_toggle)
        .iter()
        .any(|(m, from, _)| m == "toggle" && from == &["form: flip(item)".to_string()]));
}

#[test]
fn a_name_two_files_of_a_folder_declare_is_named_after_each_file() {
    let mut files = front_end();
    files.push((
        "web/src/api/index.ts",
        "export class ApiError extends Error {}\nexport function get() {}\n",
    ));
    files.push((
        "web/src/api/epic.ts",
        "export class ApiError extends Error {}\nexport interface Epic { id: string }\nexport function load() { throw new ApiError() }\n",
    ));
    files.push((
        "web/src/views/EpicView.vue",
        "<template><p /></template>\n<script setup lang=\"ts\">\nimport { ApiError } from '@/api/epic'\nfunction fail() { throw new ApiError() }\n</script>\n",
    ));
    let (_, units, libraries) = read(&files);
    let snap = assemble(
        &TsAssembly,
        &units,
        libraries,
        &ClassRoles::default(),
        &MemberKinds::default(),
    );
    // Both survive, each named after its file; a name only one file declares keeps its plain id.
    assert_eq!(class(&snap, "web.api.api.ApiError").name, "ApiError");
    assert_eq!(class(&snap, "web.api.epic.ApiError").package, "web.api");
    assert!(!snap.classes.contains_key("web.api.ApiError"));
    assert!(snap.classes.contains_key("web.api.Epic"));
    // Imports and code inside the file find the right one.
    assert_eq!(
        relations(link(&snap, "web.views.EpicView", "web.api.epic.ApiError")),
        [Relation::Creates, Relation::References]
    );
    assert!(
        relations(link(&snap, "web.api.epic", "web.api.epic.ApiError"))
            .contains(&Relation::Creates)
    );
    assert!(!snap.links.contains_key(&(
        "web.views.EpicView".to_string(),
        "web.api.api.ApiError".to_string()
    )));
}

// ----- characterization: reader helpers -----

/// Runs `check` on a reader over `src`, with the doc comments the lexer found.
fn with_reader(src: &str, check: impl FnOnce(&reader::TsReader<'_>, &[(usize, usize)])) {
    let lexed = lexer::lex(src);
    let r = reader::TsReader::new(src, &lexed.tokens);
    check(&r, &lexed.docs);
}

#[test]
fn skip_angle_returns_the_index_after_the_matching_angle() {
    // `<` 0, `A` 1, `,` 2, `B` 3, `<` 4, `C` 5, `>` 6, `>` 7, `x` 8.
    with_reader("<A, B<C>> x", |r, _| assert_eq!(r.skip_angle(0), 8));
}

#[test]
fn skip_angle_ignores_the_angle_of_an_arrow_and_skips_brackets_whole() {
    // `<` 0 `F` 1 `extends` 2 `(` 3 `a` 4 `:` 5 `A` 6 `)` 7 `=` 8 `>` 9 `B` 10 `>` 11 `x` 12.
    with_reader("<F extends (a: A) => B> x", |r, _| {
        assert_eq!(r.skip_angle(0), 12)
    });
    // A `>` after a `=` with a space between is a closing angle.
    with_reader("<A = > x", |r, _| assert_eq!(r.skip_angle(0), 4));
    // The `;` and `}` of an object type are skipped with its braces.
    with_reader("<{ a: B; c: D }> x", |r, _| assert_eq!(r.skip_angle(0), 11));
}

#[test]
fn skip_angle_stops_at_a_semicolon_or_a_closing_brace() {
    for stop in [";", "}"] {
        let src = format!("<A {stop} B> x");
        // Returns the index of the stop character itself.
        with_reader(&src, |r, _| assert_eq!(r.skip_angle(0), 2, "{src}"));
    }
    // A `)` does not stop it.
    with_reader("<A ) > x", |r, _| assert_eq!(r.skip_angle(0), 4));
    // An unclosed bracket inside, or the end, gives the number of tokens.
    for src in ["<A {", "<A (", "<A [", "<A, B"] {
        let len = lexer::lex(src).tokens.len();
        with_reader(src, |r, _| assert_eq!(r.skip_angle(0), len, "{src}"));
    }
}

#[test]
fn after_dot_looks_at_one_token_only() {
    with_reader("a.b", |r, _| {
        assert!(r.after_dot(2));
        assert!(!r.after_dot(0));
    });
    // `?.` ends with a `.`, and so does a spread.
    with_reader("a?.b", |r, _| assert!(r.after_dot(3)));
    with_reader("...rest", |r, _| assert!(r.after_dot(3)));
}

#[test]
fn line_of_past_the_last_token_is_the_line_of_the_end_of_the_source() {
    with_reader("a\nb\n", |r, _| {
        assert_eq!(r.line_of(0), 1);
        assert_eq!(r.line_of(1), 2);
        assert_eq!(r.line_of(2), 3, "one past the end");
        assert_eq!(r.line_of_offset(4), 3);
        assert_eq!(r.line_of_offset(99), 3);
    });
    with_reader("a\nb", |r, _| {
        assert_eq!(r.line_of(0), 1);
        assert_eq!(r.line_of(1), 2);
        assert_eq!(r.line_of(2), 2, "one past the end");
        assert_eq!(r.line_of_offset(3), 2);
        assert_eq!(r.line_of_offset(99), 2);
    });
    with_reader("", |r, _| assert_eq!(r.line_of(0), 1));
}

#[test]
fn text_clamps_the_end_to_the_last_token() {
    with_reader("a  +\n\t b", |r, _| {
        assert_eq!(r.text(0, 3), "a + b");
        assert_eq!(r.text(1, 99), "+ b");
        assert_eq!(r.text(3, 99), "");
        assert_eq!(r.text(2, 1), "");
    });
}

// ----- characterization: which doc comment belongs to a declaration -----

/// The text of the doc before token `i`.
fn doc_text(src: &str, i: usize) -> Option<String> {
    let lexed = lexer::lex(src);
    let r = reader::TsReader::new(src, &lexed.tokens);
    r.doc_before(i, &lexed.docs)
        .map(|(a, b)| src[a..b].to_string())
}

#[test]
fn a_doc_right_before_a_token_is_its_doc() {
    assert_eq!(
        doc_text("/** Doc. */\nconst a = 1", 0).as_deref(),
        Some("/** Doc. */")
    );
    assert_eq!(
        doc_text("/** Doc. */ const a = 1", 0).as_deref(),
        Some("/** Doc. */")
    );
    // A doc before an earlier token is not the doc of a later one.
    assert_eq!(doc_text("/** Doc. */\nconst a = 1", 1), None);
    assert_eq!(doc_text("const a = 1", 0), None);
    assert_eq!(doc_text("/** Doc. */", 0), None, "no token");
}

#[test]
fn a_blank_line_cuts_a_doc_off() {
    assert_eq!(doc_text("/** Doc. */\n\nconst a = 1", 0), None);
    assert_eq!(doc_text("/** Doc. */\n  \t\nconst a = 1", 0), None);
}

#[test]
fn of_two_docs_only_the_last_one_is_looked_at() {
    assert_eq!(
        doc_text("/** One. */\n/** Two. */\nconst a = 1", 0).as_deref(),
        Some("/** Two. */")
    );
    assert_eq!(
        doc_text("/** One. */\n\n/** Two. */\nconst a = 1", 0).as_deref(),
        Some("/** Two. */")
    );
    // When the last one is cut off, the one before is not taken instead.
    assert_eq!(doc_text("/** One. */\n/** Two. */\n\nconst a = 1", 0), None);
}

#[test]
fn function_summaries_follow_the_doc_rule() {
    let src = "/** Lists. */\nexport function a() {}\n\n/** Gone. */\n\nexport function b() {}\n/** One. */\n/** Two. */\nexport function c() {}\n";
    let path = "web/src/api/x.ts";
    let project = Project {
        paths: [path.to_string()].into(),
        ..Project::default()
    };
    let parsed = build::parse(path, src, &project, &BTreeMap::new());
    let summaries: Vec<(String, String)> = parsed.types[0]
        .methods
        .iter()
        .map(|m| (m.name.clone(), m.summary.clone()))
        .collect();
    assert_eq!(
        summaries,
        [
            ("a".to_string(), "Lists.".to_string()),
            ("b".to_string(), String::new()),
            ("c".to_string(), "Two.".to_string()),
        ]
    );
}

// ----- characterization: assembly of TypeScript units -----

/// A TypeScript unit made by hand, without the reader.
fn ts_unit(path: &str, package: &str, types: Vec<TypeDecl>, routes: &[(&str, &str)]) -> Unit {
    Unit {
        path: path.into(),
        blob: format!("blob-{path}"),
        parsed: ParsedFile {
            package: package.into(),
            types,
            lines: 5,
            language: Language::TypeScript,
            routes: routes
                .iter()
                .map(|(p, c)| Route {
                    path: p.to_string(),
                    component: c.to_string(),
                })
                .collect(),
            ..ParsedFile::default()
        },
    }
}

fn ts_decl(name: &str, kind: ClassType, methods: Vec<MethodDecl>) -> TypeDecl {
    TypeDecl {
        name: name.into(),
        kind,
        methods,
        ..TypeDecl::default()
    }
}

fn ts_method(name: &str) -> MethodDecl {
    MethodDecl {
        name: name.into(),
        key: format!("{name}()"),
        ..MethodDecl::default()
    }
}

fn with_request(name: &str) -> MethodDecl {
    MethodDecl {
        request: Some(crate::model::Http {
            verb: "GET".into(),
            path: "/x".into(),
        }),
        ..ts_method(name)
    }
}

fn assemble_with(units: &[Unit], roles: &str) -> Snapshot {
    let roles = ClassRoles::parse(roles).expect("valid roles");
    assemble(
        &TsAssembly,
        units,
        BTreeSet::new(),
        &roles,
        &MemberKinds::default(),
    )
}

#[test]
fn a_routed_component_gets_an_entry_point_and_the_page_role() {
    let units = [
        ts_unit(
            "web/src/router/index.ts",
            "web.router",
            vec![],
            &[
                ("/a", "web::views::A"),
                ("/b", "web::views::A"),
                ("/a", "web::views::A"),
                ("/s", "web::views::NoSetup"),
                ("/r", "web::views::RoleView"),
                ("/x", "web::views::Missing"),
            ],
        ),
        ts_unit(
            "web/src/views/A.vue",
            "web.views",
            vec![ts_decl(
                "A",
                ClassType::Component,
                vec![ts_method("setup"), ts_method("other")],
            )],
            &[],
        ),
        ts_unit(
            "web/src/views/NoSetup.vue",
            "web.views",
            vec![ts_decl(
                "NoSetup",
                ClassType::Component,
                vec![ts_method("x")],
            )],
            &[],
        ),
        ts_unit(
            "web/src/views/RoleView.vue",
            "web.views",
            vec![ts_decl(
                "RoleView",
                ClassType::Component,
                vec![ts_method("setup")],
            )],
            &[],
        ),
        ts_unit(
            "web/src/views/Plain.vue",
            "web.views",
            vec![ts_decl(
                "Plain",
                ClassType::Component,
                vec![ts_method("setup")],
            )],
            &[],
        ),
    ];
    let snap = assemble_with(&units, "[[rules]]\nsuffix = \"View\"\nrole = \"Screen\"\n");
    let a = &snap.classes["web.views.A"];
    let setup = &a.methods[0];
    assert_eq!(setup.kind, MethodKind::Endpoint);
    // Every path that shows the component, each once, in route order.
    assert_eq!(
        setup.trigger.as_ref().map(|t| (t.kind, t.name.as_str())),
        Some((TriggerKind::Route, "/a, /b"))
    );
    assert_eq!(a.methods[1].kind, MethodKind::Operation);
    assert_eq!(a.role, "Page");
    // Without `setup` it still becomes a page.
    let no_setup = &snap.classes["web.views.NoSetup"];
    assert_eq!(no_setup.role, "Page");
    assert!(no_setup.methods[0].trigger.is_none());
    // A role from the table is kept, but `setup` is still the entry point.
    let role_view = &snap.classes["web.views.RoleView"];
    assert_eq!(role_view.role, "Screen");
    assert_eq!(role_view.methods[0].kind, MethodKind::Endpoint);
    // A component no route shows: `setup` keeps the kind the reader gave (here none).
    let plain = &snap.classes["web.views.Plain"];
    assert_eq!(plain.role, "");
    assert_eq!(plain.methods[0].kind, MethodKind::Operation);
    assert!(plain.methods[0].trigger.is_none());
}

#[test]
fn only_a_typescript_module_that_sends_requests_is_an_api_client() {
    let units = [
        ts_unit(
            "web/src/api/a.ts",
            "web.api",
            vec![ts_decl(
                "a",
                ClassType::Module,
                vec![ts_method("x"), with_request("y")],
            )],
            &[],
        ),
        ts_unit(
            "web/src/api/b.ts",
            "web.api",
            vec![ts_decl("b", ClassType::Module, vec![ts_method("x")])],
            &[],
        ),
        ts_unit(
            "web/src/api/c.ts",
            "web.api",
            vec![ts_decl("C", ClassType::Class, vec![with_request("y")])],
            &[],
        ),
        ts_unit(
            "web/src/api/d.ts",
            "web.api",
            vec![ts_decl(
                "dGateway",
                ClassType::Module,
                vec![with_request("y")],
            )],
            &[],
        ),
        ts_unit(
            "web/src/stores/s.ts",
            "web.stores",
            vec![ts_decl("s", ClassType::Store, vec![with_request("y")])],
            &[],
        ),
    ];
    let snap = assemble_with(
        &units,
        "[[rules]]\nsuffix = \"Gateway\"\nrole = \"Gateway\"\n",
    );
    let role = |fqn: &str| snap.classes[fqn].role.clone();
    assert_eq!(role("web.api.a"), "API client");
    assert_eq!(role("web.api.b"), "", "sends nothing");
    assert_eq!(role("web.api.C"), "", "a class is no module");
    assert_eq!(
        role("web.api.dGateway"),
        "Gateway",
        "a role from the table wins"
    );
    assert_eq!(role("web.stores.s"), "", "a store is no module");
}

#[test]
fn typescript_method_kinds_after_assembly() {
    let method =
        |name: &str, kind: MethodKind, visibility: Visibility, is_static: bool, ret: &str| {
            MethodDecl {
                kind,
                visibility,
                is_static,
                return_type: ret.into(),
                ..ts_method(name)
            }
        };
    let public = Visibility::Public;
    let private = Visibility::Private;
    let op = MethodKind::Operation;
    let class_methods = vec![
        method("getter", MethodKind::Accessor, private, false, ""),
        method("over", MethodKind::Override, private, false, ""),
        method("ctor", MethodKind::Constructor, private, false, ""),
        method("entry", MethodKind::Endpoint, private, true, "Foo"),
        method("make", op, public, true, "Promise<Foo>"),
        method("makePrivate", op, private, true, "Foo"),
        method("notMine", op, public, true, "FooBar"),
        method("nonStatic", op, public, false, "Foo"),
        method("hidden", op, private, false, ""),
        // A kind the reader set but that is not kept is worked out again.
        method("wasFactory", MethodKind::Factory, public, false, ""),
        method("wasHelper", MethodKind::Helper, public, false, ""),
        method("plain", op, public, false, ""),
    ];
    let units = [
        ts_unit(
            "web/src/types/foo.ts",
            "web.types",
            vec![ts_decl("Foo", ClassType::Class, class_methods)],
            &[],
        ),
        ts_unit(
            "web/src/types/bar.ts",
            "web.types",
            vec![ts_decl(
                "Bar",
                ClassType::Module,
                vec![method("of", op, public, true, "Bar")],
            )],
            &[],
        ),
    ];
    let snap = assemble_with(&units, "");
    let kinds: Vec<(&str, MethodKind)> = snap.classes["web.types.Foo"]
        .methods
        .iter()
        .map(|m| (m.name.as_str(), m.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("getter", MethodKind::Accessor),
            ("over", MethodKind::Override),
            ("ctor", MethodKind::Constructor),
            ("entry", MethodKind::Endpoint),
            ("make", MethodKind::Factory),
            // A private static method returning the class is a factory, not a helper.
            ("makePrivate", MethodKind::Factory),
            ("notMine", MethodKind::Operation),
            ("nonStatic", MethodKind::Operation),
            ("hidden", MethodKind::Helper),
            ("wasFactory", MethodKind::Operation),
            ("wasHelper", MethodKind::Operation),
            ("plain", MethodKind::Operation),
        ]
    );
    // Only a class has factories.
    assert_eq!(
        snap.classes["web.types.Bar"].methods[0].kind,
        MethodKind::Operation
    );
}

#[test]
fn typescript_field_kinds_are_the_ones_the_reader_set() {
    let field = |name: &str, kind: FieldKind, type_name: &str| crate::model::Field {
        name: name.into(),
        kind,
        type_name: type_name.into(),
        is_static: true,
        is_final: true,
        ..crate::model::Field::default()
    };
    let mut holder = ts_decl("Holder", ClassType::Component, vec![]);
    holder.fields = vec![
        // Static and final, which the Java rules would make a constant.
        field("evt", FieldKind::Event, ""),
        field("state", FieldKind::State, "Svc"),
        field("dep", FieldKind::Dependency, "number"),
    ];
    let units = [
        ts_unit("web/src/views/Holder.vue", "web.views", vec![holder], &[]),
        ts_unit(
            "web/src/views/Svc.ts",
            "web.views",
            vec![ts_decl("Svc", ClassType::Class, vec![ts_method("run")])],
            &[],
        ),
    ];
    let snap = assemble_with(&units, "");
    let kinds: Vec<(&str, FieldKind)> = snap.classes["web.views.Holder"]
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("evt", FieldKind::Event),
            ("state", FieldKind::State),
            ("dep", FieldKind::Dependency)
        ]
    );
}
