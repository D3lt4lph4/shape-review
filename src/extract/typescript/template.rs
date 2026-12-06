//! Reads the `<template>` of a Vue component, without parsing its expressions deeply: the
//! components it uses (tags in PascalCase or with a dash), the handlers bound to events
//! (`@click="save"`, `v-on:submit.prevent="onSubmit(x)"`, `@click="visible = false"`), and the
//! names its expressions mention (`{{ }}`, `v-if`, `v-for`, `:prop`).

use super::lexer;
use crate::extract::syntax::token::Token;

/// Tags that are part of Vue or the router, not components of the project.
const BUILT_IN: &[&str] = &[
    "RouterLink",
    "RouterView",
    "Transition",
    "TransitionGroup",
    "KeepAlive",
    "Component",
    "Slot",
    "Teleport",
    "Suspense",
    "Template",
];

/// A handler bound to an event in the template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handler {
    /// The event name without modifiers (`click`, `saved`).
    pub event: String,
    /// The tag it is on, as written.
    pub tag: String,
    /// The handler as written (`save`, `save(item)`, `store.toggle(g)`, `visible = false`).
    pub code: String,
    /// Where `code` starts in the template text, in bytes.
    pub at: usize,
    /// The function the handler names or calls when that is all it does: `save` for `save`,
    /// `save(item)` and `() => save(item)`; `None` for anything else.
    pub call: Option<String>,
}

/// What a template uses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Template {
    /// Component tags, in PascalCase (`foo-bar` is given as `FooBar`), each once, in order.
    pub components: Vec<String>,
    pub handlers: Vec<Handler>,
    /// Names mentioned in expressions (not after a `.`), each once.
    pub names: Vec<String>,
}

/// Reads the template text `src`.
pub fn read(src: &str) -> Template {
    let mut out = Template::default();
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"<!--") {
            i = src[i..].find("-->").map_or(bytes.len(), |k| i + k + 3);
            continue;
        }
        if bytes[i..].starts_with(b"{{") {
            let end = src[i..].find("}}").map_or(bytes.len(), |k| i + k);
            add_names(&mut out.names, &src[i + 2..end]);
            i = end + 2;
            continue;
        }
        if bytes[i] == b'<' && bytes.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            i = tag(src, i + 1, &mut out);
            continue;
        }
        i += 1;
    }
    out
}

/// Reads the tag whose name starts at `start`; returns the index after it.
fn tag(src: &str, start: usize, out: &mut Template) -> usize {
    let bytes = src.as_bytes();
    let name_end = (start..bytes.len())
        .find(|&k| !(bytes[k].is_ascii_alphanumeric() || matches!(bytes[k], b'-' | b'.' | b'_')))
        .unwrap_or(bytes.len());
    let name = &src[start..name_end];
    let component = component_name(name);
    if let Some(c) = &component {
        if !out.components.contains(c) {
            out.components.push(c.clone());
        }
    }
    let mut i = name_end;
    while i < bytes.len() {
        match bytes[i] {
            b'>' => return i + 1,
            b if b.is_ascii_whitespace() || b == b'/' || b >= 0x80 => i += 1,
            _ => {
                let attr_end = (i..bytes.len())
                    .find(|&k| bytes[k].is_ascii_whitespace() || matches!(bytes[k], b'=' | b'>'))
                    .unwrap_or(bytes.len());
                let attr = &src[i..attr_end];
                i = attr_end;
                if bytes.get(i) != Some(&b'=') {
                    continue;
                }
                let quote = bytes.get(i + 1).copied().unwrap_or(b'"');
                if quote != b'"' && quote != b'\'' {
                    i += 1;
                    continue;
                }
                let value_end = src[i + 2..]
                    .find(char::from(quote))
                    .map_or(bytes.len(), |k| i + 2 + k);
                let value = &src[i + 2..value_end];
                attribute(attr, (value, i + 2), name, out);
                i = value_end + 1;
            }
        }
    }
    bytes.len()
}

/// Reads one attribute of the tag `tag`, whose value starts at byte `at` of the template.
fn attribute(attr: &str, (value, at): (&str, usize), tag: &str, out: &mut Template) {
    let event = attr
        .strip_prefix('@')
        .or_else(|| attr.strip_prefix("v-on:"))
        .map(|e| e.split('.').next().unwrap_or(e));
    if let Some(event) = event {
        add_names(&mut out.names, value);
        if !value.trim().is_empty() {
            out.handlers.push(Handler {
                event: event.to_string(),
                tag: tag.to_string(),
                code: value.to_string(),
                at,
                call: single_call(value),
            });
        }
        return;
    }
    if attr.starts_with(':') || attr.starts_with("v-") {
        add_names(&mut out.names, value);
    }
}

/// The PascalCase name of a component tag, or `None` for an HTML element or a built-in tag.
pub fn component_name(tag: &str) -> Option<String> {
    let pascal = if tag.contains('-') {
        tag.split('-')
            .map(|part| {
                let mut chars = part.chars();
                chars
                    .next()
                    .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
                    .unwrap_or_default()
            })
            .collect()
    } else if tag.starts_with(|c: char| c.is_ascii_uppercase()) {
        tag.to_string()
    } else {
        return None;
    };
    (!BUILT_IN.contains(&pascal.as_str())).then_some(pascal)
}

/// The function a handler names or calls when that is all it does: a bare name (`save`), one
/// call of a bare name (`save(item)`), either inside an arrow function (`() => save(item)`,
/// `e => save(e)`). `None` for anything else, such as `store.save()`, `a = 1` or `a(); b()`.
fn single_call(value: &str) -> Option<String> {
    let lexed = lexer::lex(value);
    let toks: Vec<Token<'_>> = lexed.tokens.iter().map(|t| t.token).collect();
    let mut k = 0;
    // An arrow function around the call: `() =>`, `(e) =>` or `e =>`.
    let arrow = toks
        .iter()
        .position(|t| *t == Token::Symbol('='))
        .filter(|&eq| toks.get(eq + 1) == Some(&Token::Symbol('>')));
    if let Some(eq) = arrow {
        let head = &toks[..eq];
        let params_only = head
            .iter()
            .all(|t| matches!(t, Token::Ident(_) | Token::Symbol('(' | ')' | ',')));
        if !params_only {
            return None;
        }
        k = eq + 2;
    }
    let Some(Token::Ident(name)) = toks.get(k) else {
        return None;
    };
    let mut rest = &toks[k + 1..];
    if rest.last() == Some(&Token::Symbol(';')) {
        rest = &rest[..rest.len() - 1];
    }
    let called_once = match rest {
        [] => true,
        [Token::Symbol('('), .., Token::Symbol(')')] => closes_at_end(rest),
        _ => false,
    };
    called_once.then(|| name.to_string())
}

/// Whether the `(` that starts `toks` is closed by the last token, and not before.
fn closes_at_end(toks: &[Token<'_>]) -> bool {
    let mut depth = 0usize;
    for (k, t) in toks.iter().enumerate() {
        match t {
            Token::Symbol('(') => depth += 1,
            Token::Symbol(')') => {
                depth -= 1;
                if depth == 0 {
                    return k == toks.len() - 1;
                }
            }
            _ => {}
        }
    }
    false
}

/// Adds the names an expression mentions (not after a `.`) to `names`.
fn add_names(names: &mut Vec<String>, expr: &str) {
    let lexed = lexer::lex(expr);
    for (k, t) in lexed.tokens.iter().enumerate() {
        let Token::Ident(word) = t.token else {
            continue;
        };
        let after_dot = k > 0 && lexed.tokens[k - 1].token == Token::Symbol('.');
        if !after_dot && !names.iter().any(|n| n == word) {
            names.push(word.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_handlers_and_names() {
        let t = read(SAMPLE);
        assert_eq!(t.components, ["TaskCard", "EditPanel"]);
        let handlers: Vec<(&str, &str, &str, Option<&str>)> = t
            .handlers
            .iter()
            .map(|h| {
                (
                    h.event.as_str(),
                    h.tag.as_str(),
                    h.code.as_str(),
                    h.call.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            handlers,
            [
                ("saved", "task-card", "onSaved", Some("onSaved")),
                ("click", "button", "save(item)", Some("save")),
                ("keyup", "button", "open = true", None),
                ("reverted", "EditPanel", "() => reload(id)", Some("reload")),
            ]
        );
        let first = &t.handlers[0];
        assert_eq!(
            &src_of(&t)[first.at..first.at + first.code.len()],
            "onSaved"
        );
        for name in ["loading", "formatDate", "item", "task", "open", "id"] {
            assert!(t.names.iter().any(|n| n == name), "{name}");
        }
        assert!(!t.names.iter().any(|n| n == "at"));
    }

    const SAMPLE: &str = "<div v-if=\"loading\">{{ formatDate(item.at) }}<router-link to=\"/\">x</router-link>\n<task-card :task=\"task\" @saved=\"onSaved\" />\n<button @click.prevent=\"save(item)\" @keyup.enter=\"open = true\">Save</button>\n<RouterView/><EditPanel v-on:reverted=\"() => reload(id)\"></EditPanel><!-- <Hidden @click=\"no\"/> --></div>";

    fn src_of(_: &Template) -> &'static str {
        SAMPLE
    }

    #[test]
    fn only_a_lone_name_or_call_is_a_single_call() {
        assert_eq!(single_call("save").as_deref(), Some("save"));
        assert_eq!(single_call(" save(item, 2); ").as_deref(), Some("save"));
        assert_eq!(single_call("(e) => save(e)").as_deref(), Some("save"));
        assert_eq!(single_call("e => save(e)").as_deref(), Some("save"));
        assert_eq!(single_call("store.toggleWorkflowFilter(g)"), None);
        assert_eq!(single_call("visible = false"), None);
        assert_eq!(single_call("save(a); close()"), None);
        assert_eq!(single_call("save(a)(b)"), None);
        assert_eq!(single_call("a => a.b = 1"), None);
    }

    #[test]
    fn html_and_built_in_tags_are_not_components() {
        assert_eq!(component_name("div"), None);
        assert_eq!(component_name("router-view"), None);
        assert_eq!(component_name("transition-group"), None);
        assert_eq!(component_name("epic-node"), Some("EpicNode".to_string()));
        assert_eq!(
            component_name("MarkdownPreview"),
            Some("MarkdownPreview".to_string())
        );
    }
}
