//! End-to-end tests of the TypeScript reader: a git repository holding a Java back end and a Vue
//! front end, read with `shape snapshot`, `shape diff` and `shape mrs`.

mod common;

use common::{git, git_available, node, read_json, run_shape, write, TempDir};
use serde_json::Value;

const PACKAGE: &str = r#"{ "name": "web", "dependencies": { "vue": "^3", "pinia": "^2" }, "devDependencies": { "vite": "^5" } }"#;

const API: &str = "/** Talks to the back end. */\nconst BASE = '/api'\n\nasync function request<T>(path: string, init: RequestInit = {}): Promise<T> {\n  const res = await fetch(`${BASE}${path}`, init)\n  return res.json()\n}\n\nexport function listTasks() {\n  return request('/tasks')\n}\n\nexport function closeTask(id: string) {\n  return request(`/tasks/${id}/close`, { method: 'POST' })\n}\n";

const STORE: &str = "import { defineStore } from 'pinia'\nimport { ref } from 'vue'\nimport { listTasks, closeTask } from '@/api'\n\nexport const useTaskStore = defineStore('tasks', () => {\n  const tasks = ref<string[]>([])\n  async function load() {\n    tasks.value = await listTasks()\n  }\n  async function closeAll() {\n    for (const t of tasks.value) await closeTask(t)\n  }\n  return { tasks, load, closeAll }\n})\n";

const STORE_HEAD: &str = "import { defineStore } from 'pinia'\nimport { ref } from 'vue'\nimport { listTasks, closeTask } from '@/api'\n\nexport const useTaskStore = defineStore('tasks', () => {\n  const tasks = ref<string[]>([])\n  async function load() {\n    tasks.value = await listTasks()\n  }\n  async function closeAll() {\n    for (const t of tasks.value) {\n      if (t) await closeTask(t)\n    }\n  }\n  return { tasks, load, closeAll }\n})\n";

const VIEW: &str = "<template>\n  <button @click=\"closeAll\">Close all</button>\n</template>\n<script setup lang=\"ts\">\nimport { onMounted } from 'vue'\nimport { useTaskStore } from '@/stores/tasks'\n\nconst store = useTaskStore()\nonMounted(() => store.load())\nfunction closeAll() {\n  store.closeAll()\n}\n</script>\n";

const ROUTER: &str = "import { createRouter, createWebHistory } from 'vue-router'\nimport Tasks from '@/views/Tasks.vue'\n\nexport default createRouter({\n  history: createWebHistory(),\n  routes: [{ path: '/tasks', component: Tasks }],\n})\n";

const BADGE: &str = "<template><span>{{ label }}</span></template>\n<script setup lang=\"ts\">\nimport { storeToRefs } from 'pinia'\ndefineProps<{ label: string }>()\n</script>\n";

const CONTROLLER: &str = "package com.x.web;\n\nimport org.springframework.web.bind.annotation.RestController;\nimport lombok.RequiredArgsConstructor;\n\n/** Serves tasks. */\n@RestController\n@RequestMapping(\"/api/tasks\")\npublic class TaskController {\n  @GetMapping\n  public String list() { return null; }\n  @PostMapping(\"/{id}/close\")\n  public void close() { }\n}\n";

const POM: &str = "<project><dependencies><dependency><groupId>org.springframework.boot</groupId><artifactId>spring-boot-starter-web</artifactId></dependency></dependencies></project>";

fn ids(graph: &Value, kind: &str) -> Vec<String> {
    let mut found: Vec<String> = graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter(|n| n["kind"] == kind)
        .map(|n| n["id"].as_str().expect("id").to_string())
        .collect();
    found.sort();
    found
}

fn find_link<'a>(graph: &'a Value, from: &str, to: &str) -> &'a Value {
    graph["links"]
        .as_array()
        .expect("links")
        .iter()
        .find(|l| l["from"] == from && l["to"] == to)
        .unwrap_or_else(|| panic!("no link {from} -> {to}"))
}

fn method<'a>(graph: &'a Value, class: &str, name: &str) -> &'a Value {
    node(graph, class)["methods"]
        .as_array()
        .expect("methods")
        .iter()
        .find(|m| m["name"] == name && m["status"] != "removed")
        .unwrap_or_else(|| panic!("no method {name} in {class}"))
}

#[test]
fn a_java_and_vue_repository_makes_one_graph_with_two_trees() {
    if !git_available() {
        eprintln!("SKIPPED: the `git` executable is not available");
        return;
    }
    let dir = TempDir::new("mixed-vue");
    let repo = dir.path().join("mixed");
    std::fs::create_dir_all(&repo).expect("creates repo folder");
    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, "backend/pom.xml", POM);
    write(
        &repo,
        "backend/src/main/java/com/x/web/TaskController.java",
        CONTROLLER,
    );
    write(&repo, "frontend/package.json", PACKAGE);
    write(&repo, "frontend/src/api/index.ts", API);
    write(&repo, "frontend/src/stores/tasks.ts", STORE);
    write(&repo, "frontend/src/views/Tasks.vue", VIEW);
    write(&repo, "frontend/src/router/index.ts", ROUTER);
    write(
        &repo,
        "frontend/src/views/Tasks.spec.ts",
        "import x from 'y'\n",
    );
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    git(&repo, &["checkout", "-q", "-b", "feature"]);
    write(&repo, "frontend/src/stores/tasks.ts", STORE_HEAD);
    write(&repo, "frontend/src/components/Badge.vue", BADGE);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "head"]);
    let repo_arg = repo.to_str().expect("utf-8 path");
    let missing = dir.path().join("none.toml");
    let missing = missing.to_str().expect("utf-8 path");

    // ----- a single commit: both languages, each under its own root -----
    let snap_out = dir.path().join("snapshot.json");
    let snap_arg = snap_out.to_str().expect("utf-8 path");
    run_shape(&[
        "snapshot", "--repo", repo_arg, "--rev", "main", "--out", snap_arg, "--roles", missing,
    ]);
    let snap = read_json(&snap_out);
    assert_eq!(snap["version"], 10);
    assert_eq!(
        ids(&snap, "class"),
        [
            "cls:com.x.web.TaskController",
            "cls:frontend.api.api",
            "cls:frontend.stores.tasks",
            "cls:frontend.views.Tasks",
        ]
    );
    let top = node(&snap, "pkg:");
    assert!(top["parent"].is_null());
    assert_eq!(top["name"], "(root)");
    assert_eq!(node(&snap, "pkg:com.x.web")["parent"], "pkg:");
    assert_eq!(node(&snap, "pkg:com.x.web")["lang"], "java");
    assert_eq!(node(&snap, "pkg:frontend")["parent"], "pkg:");
    assert_eq!(node(&snap, "pkg:frontend")["lang"], "typescript");
    assert_eq!(node(&snap, "pkg:frontend.views")["parent"], "pkg:frontend");
    assert_eq!(node(&snap, "cls:frontend.views.Tasks")["type"], "component");
    assert_eq!(
        node(&snap, "cls:frontend.views.Tasks")["lang"],
        "typescript"
    );
    assert_eq!(node(&snap, "cls:frontend.stores.tasks")["type"], "store");
    assert_eq!(node(&snap, "cls:com.x.web.TaskController")["lang"], "java");
    assert!(ids(&snap, "library").contains(&"lib:npm:vue".to_string()));
    assert!(!ids(&snap, "library").contains(&"lib:npm:vite".to_string()));
    // The route, the handler and the hook are entry points.
    let setup = method(&snap, "cls:frontend.views.Tasks", "setup");
    assert_eq!(setup["kind"], "endpoint");
    assert_eq!(setup["trigger"]["kind"], "route");
    assert_eq!(setup["trigger"]["name"], "/tasks");
    assert_eq!(setup["callsSelf"][0], "onMounted");
    assert_eq!(
        method(&snap, "cls:frontend.views.Tasks", "closeAll")["trigger"]["kind"],
        "event"
    );
    // A stack runs from the click through the store and the API module into the controller.
    let to_store = find_link(
        &snap,
        "cls:frontend.views.Tasks",
        "cls:frontend.stores.tasks",
    );
    assert_eq!(to_store["calls"][1]["method"], "closeAll");
    let to_api = find_link(&snap, "cls:frontend.stores.tasks", "cls:frontend.api.api");
    assert_eq!(to_api["calls"][1]["method"], "closeTask");
    assert_eq!(to_api["calls"][1]["inLoop"][0], "closeAll");
    let close = method(&snap, "cls:frontend.api.api", "closeTask");
    assert_eq!(close["request"]["verb"], "POST");
    assert_eq!(close["request"]["path"], "/api/tasks/{id}/close");
    let http = find_link(
        &snap,
        "cls:frontend.api.api",
        "cls:com.x.web.TaskController",
    );
    assert_eq!(http["relations"][0], "requests");
    assert_eq!(http["calls"][1]["method"], "close");
    assert_eq!(http["calls"][1]["from"][0], "closeTask");

    // ----- `--lang` keeps one language, with its root at the top -----
    run_shape(&[
        "snapshot",
        "--repo",
        repo_arg,
        "--rev",
        "main",
        "--out",
        snap_arg,
        "--roles",
        missing,
        "--lang",
        "typescript",
    ]);
    let only = read_json(&snap_out);
    assert!(ids(&only, "class")
        .iter()
        .all(|id| id.starts_with("cls:frontend.")));
    assert!(node(&only, "pkg:frontend")["parent"].is_null());

    // ----- two commits -----
    let diff_out = dir.path().join("diff.json");
    run_shape(&[
        "diff",
        "--repo",
        repo_arg,
        "--base",
        "main",
        "--head",
        "feature",
        "--out",
        diff_out.to_str().expect("utf-8 path"),
        "--roles",
        missing,
    ]);
    let diff = read_json(&diff_out);
    assert_eq!(
        node(&diff, "cls:frontend.components.Badge")["status"],
        "added"
    );
    assert_eq!(
        node(&diff, "cls:frontend.stores.tasks")["status"],
        "changed"
    );
    assert_eq!(
        node(&diff, "cls:com.x.web.TaskController")["status"],
        "unchanged"
    );
    let heavier = method(&diff, "cls:frontend.stores.tasks", "closeAll");
    assert_eq!(heavier["status"], "changed");
    assert_eq!(heavier["complexityBefore"]["branches"], 1);
    assert_eq!(heavier["complexity"]["branches"], 2);
    // Classes are linked to the libraries they import, with statuses that follow the diff.
    let uses = |from: &str, to: &str| common::link_status(&diff, from, to);
    assert_eq!(
        uses("cls:frontend.components.Badge", "lib:npm:pinia"),
        Some("added")
    );
    assert_eq!(
        uses("cls:frontend.stores.tasks", "lib:npm:pinia"),
        Some("unchanged")
    );
    assert_eq!(
        uses(
            "cls:com.x.web.TaskController",
            "lib:org.springframework.boot:spring-boot-starter-web"
        ),
        Some("unchanged")
    );
    // Lombok is imported but not declared in the pom: no link.
    assert!(diff["links"]
        .as_array()
        .expect("links")
        .iter()
        .all(|l| l["to"] != "lib:org.projectlombok:lombok"));
    // A changed method carries its lines at both sides; an unchanged one none.
    assert_eq!(
        heavier["sourceBefore"],
        "  async function closeAll() {\n    for (const t of tasks.value) await closeTask(t)\n  }"
    );
    assert!(heavier["source"]
        .as_str()
        .expect("source")
        .contains("      if (t) await closeTask(t)\n"));
    assert!(method(&diff, "cls:frontend.stores.tasks", "load")
        .get("source")
        .is_none());

    // ----- every method's source on request; a component's `setup` is its own statements -----
    run_shape(&[
        "snapshot", "--repo", repo_arg, "--rev", "main", "--out", snap_arg, "--roles", missing,
        "--source", "all",
    ]);
    let all = read_json(&snap_out);
    assert_eq!(
        method(&all, "cls:frontend.views.Tasks", "setup")["source"],
        "const store = useTaskStore()"
    );
    assert_eq!(
        method(&all, "cls:com.x.web.TaskController", "close")["source"],
        "  @PostMapping(\"/{id}/close\")\n  public void close() { }"
    );

    // ----- the merge request list names both languages -----
    let mrs = dir.path().join("mrs");
    run_shape(&[
        "mrs",
        "--repo",
        repo_arg,
        "--out-dir",
        mrs.to_str().expect("utf-8 path"),
        "--roles",
        missing,
    ]);
    let index = read_json(&mrs.join("index.json"));
    assert_eq!(index["lang"], "java+typescript");
    assert_eq!(index["mrs"][0]["summary"]["classes"]["added"], 1);
}
