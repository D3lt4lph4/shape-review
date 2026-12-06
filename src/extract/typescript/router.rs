//! Reads the routes of a vue-router configuration: each route's full path and the component it
//! shows, imported (`component: Dashboard`) or loaded lazily (`component: () =>
//! import('@/views/Dashboard.vue')`). Nested `children` paths are joined to their parent's.

use super::reader::TsReader;
use super::script::{self, Range};
use crate::extract::syntax::cursor::TokenCursor;

/// Finds the routes in the tokens of a file. `component_of` turns the value of a `component`
/// entry into the full name of a component: it is given the range of the value.
pub fn routes(
    r: &TsReader<'_>,
    component_of: &dyn Fn(Range) -> Option<String>,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < r.len() {
        // A list of routes: `routes = [`, `routes: [`, or `RouteRecordRaw[] = [`.
        let starts_list = r.is_sym(k, '[')
            && k > 0
            && (r.is_sym(k - 1, '=')
                || (r.is_sym(k - 1, ':') && r.is_word(k.saturating_sub(2), "routes")))
            && is_route_object(r, k + 1);
        if starts_list {
            let end = r.skip_balanced(k, '[', ']');
            read_list(r, k, "", component_of, &mut out);
            k = end;
            continue;
        }
        k += 1;
    }
    out
}

/// Whether the object literal at `open` has a `path` entry.
fn is_route_object(r: &TsReader<'_>, open: usize) -> bool {
    r.is_sym(open, '{')
        && script::object_entries(r, open)
            .iter()
            .any(|e| e.key == "path")
}

/// Reads the route objects of the list whose `[` is at `open`, under the path `parent`.
fn read_list(
    r: &TsReader<'_>,
    open: usize,
    parent: &str,
    component_of: &dyn Fn(Range) -> Option<String>,
    out: &mut Vec<(String, String)>,
) {
    let close = r.skip_balanced(open, '[', ']');
    for (a, _) in r.split_commas(open + 1, close.saturating_sub(1), false) {
        if !r.is_sym(a, '{') {
            continue;
        }
        let entries = script::object_entries(r, a);
        let Some(own) = entries
            .iter()
            .find(|e| e.key == "path")
            .and_then(|e| e.value)
            .and_then(|(v, _)| r.string_value(v))
        else {
            continue;
        };
        let path = join(parent, &own);
        if let Some(fqn) = entries
            .iter()
            .find(|e| e.key == "component")
            .and_then(|e| e.value)
            .and_then(component_of)
        {
            out.push((path.clone(), fqn));
        }
        if let Some((v, _)) = entries
            .iter()
            .find(|e| e.key == "children")
            .and_then(|e| e.value)
        {
            if r.is_sym(v, '[') {
                read_list(r, v, &path, component_of, out);
            }
        }
    }
}

/// A child path joined to its parent's: an absolute child stands alone.
fn join(parent: &str, child: &str) -> String {
    if child.starts_with('/') || parent.is_empty() {
        return child.to_string();
    }
    if child.is_empty() {
        return parent.to_string();
    }
    format!("{}/{child}", parent.trim_end_matches('/'))
}

/// The module specifier of a lazy component `() => import('...')` in `from..to`.
pub fn lazy_import(r: &TsReader<'_>, (from, to): Range) -> Option<String> {
    (from..to)
        .find(|&k| r.is_word(k, "import") && r.is_sym(k + 1, '('))
        .and_then(|k| r.string_value(k + 2))
}
