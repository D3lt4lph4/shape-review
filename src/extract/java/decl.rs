//! A small parser of Java declarations: the header of a type (modifiers, annotations, name,
//! supertypes, record components) and the members of its body (fields, methods, constructors).
//!
//! It still works on tokens and never builds a syntax tree. Anything that is not a declaration,
//! such as a method body, an initialiser or a nested type, is skipped by matching braces, so
//! lambdas and anonymous classes cannot upset the brace balance.
//!
//! While reading, the parser also marks which identifier tokens it has "consumed" as part of a
//! declared type (a field type, a parameter type, `new X`...). Each consumed type name becomes a
//! [`TypeRef`] with a specific [`Relation`]. Identifiers that nobody consumed are kept as
//! `loose` names; they become `references` links later.

mod calls;
mod http;

use super::JAVA_KEYWORDS;
use crate::extract::contract::{MethodDecl, TypeDecl, TypeRef};
use crate::extract::syntax::cursor::{LineIndex, TokenCursor};
use crate::extract::syntax::token::{Spanned, Token};
use crate::model::{ClassType, Field, Http, MethodKind, Relation, Visibility};
use calls::{type_head, BodyScan, OwnCalls};
use http::{AnnotationUse, PathPart};
use std::collections::HashMap;
use std::collections::HashSet;

/// Words that can come before a member or type declaration.
const MODIFIERS: &[&str] = &[
    "public",
    "protected",
    "private",
    "static",
    "final",
    "abstract",
    "default",
    "synchronized",
    "native",
    "strictfp",
    "transient",
    "volatile",
    "sealed",
];

/// A type as written in the source, found by [`Parser::read_type`].
struct TypeSpan {
    /// Index of the first token and of the token after the last one.
    start: usize,
    end: usize,
    /// The last name of the leading dotted chain: `Map` in `java.util.Map<K, V>`.
    head: String,
}

/// One parameter of a method, constructor or record header.
struct Param {
    type_text: String,
    name: String,
    varargs: bool,
    annotations: Vec<String>,
}

/// What is known about a method before its text is cut out.
struct MethodHead<'n> {
    name: &'n str,
    signature: String,
    visibility: Visibility,
    is_static: bool,
    constructor: bool,
    is_abstract: bool,
    annotations: Vec<String>,
    return_type: String,
    http: Option<Http>,
    /// Used as the summary when the method has no Javadoc (its `@Operation(summary = ...)`).
    fallback_summary: String,
}

/// The modifiers and annotations shared by the fields of one declaration.
struct FieldHead {
    visibility: Visibility,
    is_static: bool,
    is_final: bool,
    annotations: Vec<String>,
}

/// Reads declarations from the tokens of one file.
pub struct Parser<'a> {
    src: &'a str,
    toks: &'a [Spanned<'a>],
    lines: LineIndex,
    /// Byte ranges of the `/** */` comments.
    docs: &'a [(usize, usize)],
    /// Annotations read since the last member or type started, with their argument tokens.
    uses: Vec<AnnotationUse>,
    /// The class-level `RequestMapping` path, if any.
    class_prefix: Vec<PathPart>,
    /// `consumed[i]` is true when token `i` was read as part of a declared type or annotation.
    consumed: Vec<bool>,
    /// The bodies of the type being read, to be scanned for calls once its fields are known.
    scans: Vec<BodyScan>,
}

impl<'a> TokenCursor<'a> for Parser<'a> {
    fn src(&self) -> &'a str {
        self.src
    }
    fn toks(&self) -> &'a [Spanned<'a>] {
        self.toks
    }
    fn lines(&self) -> &LineIndex {
        &self.lines
    }

    /// The Java reader asks for the line of the last token when asked past the end, where the
    /// others give the line of the end of the source: a method that runs to the end of a file
    /// keeps the line count it always had.
    fn line_of(&self, i: usize) -> usize {
        let offset = self.toks[i.min(self.toks.len() - 1)].start;
        self.line_of_offset(offset)
    }
}

impl<'a> Parser<'a> {
    pub fn new(src: &'a str, toks: &'a [Spanned<'a>], docs: &'a [(usize, usize)]) -> Self {
        Parser {
            src,
            toks,
            lines: LineIndex::new(src),
            docs,
            uses: Vec::new(),
            class_prefix: Vec::new(),
            consumed: vec![false; toks.len()],
            scans: Vec::new(),
        }
    }

    /// Whether the token before `i` is a `.`: such a name is a member, not a type to resolve.
    fn after_dot(&self, i: usize) -> bool {
        i > 0 && self.is_sym(i - 1, '.')
    }

    /// Given `toks[i]` is `<`, returns the index after the matching `>`, or `None` when the text
    /// cannot be generics (it meets `;`, braces, parentheses or `=` first).
    fn skip_angle(&self, i: usize) -> Option<usize> {
        let mut depth = 0usize;
        let mut j = i;
        while j < self.toks.len() {
            match self.toks[j].token {
                Token::Symbol('<') => depth += 1,
                Token::Symbol('>') => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(j + 1);
                    }
                }
                Token::Symbol(';' | '{' | '}' | '(' | ')' | '=') => return None,
                _ => {}
            }
            j += 1;
        }
        None
    }

    /// Skips a broken declaration: up to and including the next `;`, or a whole `{...}` block.
    /// Never moves past the `}` that closes the enclosing body, and always moves forward.
    fn recover(&self, start: usize) -> usize {
        let mut j = start;
        while j < self.toks.len() {
            if self.is_sym(j, ';') {
                return j + 1;
            }
            if self.is_sym(j, '{') {
                return self.skip_balanced(j, '{', '}');
            }
            if self.is_sym(j, '}') {
                break;
            }
            if self.is_sym(j, '(') {
                j = self.skip_balanced(j, '(', ')');
            } else {
                j += 1;
            }
        }
        j.max(start + 1).min(self.toks.len())
    }

    // ----- annotations and types -----

    /// Reads `@Name`, `@a.b.Name` or `@Name(args)` at `i`. Returns the simple name and the index
    /// after the annotation. The name becomes an `annotated` reference; the arguments stay loose.
    fn read_annotation(&mut self, i: usize, refs: &mut Vec<TypeRef>) -> (String, usize) {
        let mut j = i + 1;
        let mut name = String::new();
        while let Some(part) = self.ident(j) {
            self.consumed[j] = true;
            name = part.to_string();
            j += 1;
            if self.is_sym(j, '.') && self.ident(j + 1).is_some() {
                j += 1;
            } else {
                break;
            }
        }
        let mut args = None;
        if self.is_sym(j, '(') {
            let close = self.skip_balanced(j, '(', ')');
            args = Some((j + 1, close.saturating_sub(1).max(j + 1)));
            j = close;
        }
        self.uses.push((name.clone(), args));
        if !name.is_empty() {
            refs.push(TypeRef {
                name: name.clone(),
                relation: Relation::Annotated,
            });
        }
        (name, j)
    }

    /// Reads a run of annotations starting at `i` (but not `@interface`). Their simple names are
    /// appended to `names` when given.
    fn read_annotations(
        &mut self,
        mut i: usize,
        refs: &mut Vec<TypeRef>,
        mut names: Option<&mut Vec<String>>,
    ) -> usize {
        while self.is_sym(i, '@') && !self.is_word(i + 1, "interface") {
            let (name, next) = self.read_annotation(i, refs);
            if let Some(list) = names.as_deref_mut() {
                list.push(name);
            }
            i = next;
        }
        i
    }

    /// Reads a type such as `Foo`, `a.b.Foo`, `Map<String, List<Bar>>`, `int[]` at `i`.
    fn read_type(&self, i: usize) -> Option<TypeSpan> {
        let mut j = i;
        let mut head = self.ident(j)?.to_string();
        j += 1;
        let mut in_chain = true;
        loop {
            if self.is_sym(j, '.') && self.ident(j + 1).is_some() {
                if in_chain {
                    head = self.ident(j + 1)?.to_string();
                }
                j += 2;
            } else if self.is_sym(j, '<') {
                j = self.skip_angle(j)?;
                in_chain = false;
            } else if self.is_sym(j, '[') && self.is_sym(j + 1, ']') {
                j += 2;
                in_chain = false;
            } else {
                break;
            }
        }
        Some(TypeSpan {
            start: i,
            end: j,
            head,
        })
    }

    /// Marks the names in `span` as used with `relation`. A name that follows a `.` is left
    /// loose, because it names a member rather than a type to look up.
    fn use_type(&mut self, span: &TypeSpan, relation: Relation, refs: &mut Vec<TypeRef>) {
        for k in span.start..span.end {
            if let Some(name) = self.ident(k) {
                if !self.after_dot(k) {
                    self.consumed[k] = true;
                    refs.push(TypeRef {
                        name: name.to_string(),
                        relation,
                    });
                }
            }
        }
    }

    // ----- types -----

    /// Parses the type declaration whose keyword (`class`, `interface`, `enum`, `record`) is at
    /// `kw`. `decl_start` is the first token of its modifiers and annotations. Returns the
    /// declaration and the index after its closing brace.
    pub fn parse_type(&mut self, decl_start: usize, kw: usize) -> Option<(TypeDecl, usize)> {
        let keyword = self.ident(kw)?;
        let is_annotation_type =
            keyword == "interface" && kw > decl_start && self.is_sym(kw - 1, '@');
        let kind = match keyword {
            "interface" if is_annotation_type => ClassType::Annotation,
            "interface" => ClassType::Interface,
            "enum" => ClassType::Enum,
            "record" => ClassType::Record,
            _ => ClassType::Class,
        };
        let name = self.ident(kw + 1)?.to_string();
        let mut decl = TypeDecl {
            name,
            kind,
            ..TypeDecl::default()
        };
        let mut refs = Vec::new();

        // Modifiers and annotations before the keyword.
        let header_end = if is_annotation_type { kw - 1 } else { kw };
        self.uses.clear();
        let mut i = decl_start;
        while i < header_end {
            if self.is_sym(i, '@') {
                i = self.read_annotations(i, &mut refs, Some(&mut decl.annotations));
            } else {
                decl.is_abstract |= self.is_word(i, "abstract");
                i += 1;
            }
        }

        self.class_prefix = self.mapping_path(&self.uses).into_iter().collect();

        // Type parameters, record components, `extends` / `implements` / `permits`.
        let mut j = kw + 2;
        if self.is_sym(j, '<') {
            j = self.skip_angle(j).unwrap_or(j + 1);
        }
        if kind == ClassType::Record && self.is_sym(j, '(') {
            let (params, after) = self.parse_params(j, Relation::Holds, &mut refs);
            decl.fields = params
                .into_iter()
                .map(|p| Field {
                    name: p.name,
                    type_name: if p.varargs {
                        format!("{}[]", p.type_text)
                    } else {
                        p.type_text
                    },
                    visibility: Visibility::Private,
                    is_final: true,
                    annotations: p.annotations,
                    ..Field::default()
                })
                .collect();
            j = after;
        }
        while j < self.toks.len() && !self.is_sym(j, '{') && !self.is_sym(j, ';') {
            let relation = match self.ident(j) {
                Some("extends") => Some(Relation::Extends),
                Some("implements") => Some(Relation::Implements),
                _ => None,
            };
            j += 1;
            let Some(relation) = relation else { continue };
            while let Some(span) = self.read_type(j) {
                if relation == Relation::Extends && kind == ClassType::Class {
                    decl.superclass = Some(span.head.clone());
                }
                decl.supertypes.push(span.head.clone());
                self.use_type(&span, relation, &mut refs);
                j = span.end;
                if self.is_sym(j, ',') {
                    j += 1;
                } else {
                    break;
                }
            }
        }

        // The body.
        let end = if self.is_sym(j, '{') {
            self.parse_body(j + 1, &mut decl, &mut refs)
        } else {
            j + 1
        };
        let end = end.min(self.toks.len());

        let scans = std::mem::take(&mut self.scans);
        let method_names: HashSet<&str> = decl
            .methods
            .iter()
            .filter(|m| !m.constructor)
            .map(|m| m.name.as_str())
            .collect();
        let found = self.find_calls(
            &scans,
            &decl.fields,
            decl.superclass.as_deref(),
            &method_names,
            &JAVA_KEYWORDS,
        );
        let mut bodies: HashMap<String, OwnCalls> = found.bodies;
        for method in &mut decl.methods {
            let facts = bodies.remove(&method.key).unwrap_or_default();
            method.calls_self = facts.calls_self;
            method.calls_self_in_loop = facts.calls_self_in_loop;
            method.complexity = facts.complexity;
        }
        decl.calls = found.calls;
        self.consume_new_expressions(decl_start, end, &mut refs);
        decl.loose = (decl_start..end)
            .filter(|&k| !self.consumed[k])
            .filter_map(|k| self.ident(k))
            .map(str::to_string)
            .collect::<HashSet<_>>();
        decl.refs = refs;
        Some((decl, end))
    }

    /// Finds `new X` in the whole declaration (bodies, initialisers, nested types) and records
    /// `X` as `creates`.
    fn consume_new_expressions(&mut self, from: usize, to: usize, refs: &mut Vec<TypeRef>) {
        for k in from..to {
            if self.is_word(k, "new") && !self.consumed[k] {
                if let Some(span) = self.read_type(k + 1) {
                    self.use_type(&span, Relation::Creates, refs);
                }
            }
        }
    }

    // ----- members -----

    /// Parses the body after its `{`. Returns the index after the matching `}`.
    fn parse_body(&mut self, mut i: usize, decl: &mut TypeDecl, refs: &mut Vec<TypeRef>) -> usize {
        if decl.kind == ClassType::Enum {
            i = self.skip_enum_constants(i);
        }
        loop {
            if i >= self.toks.len() {
                return self.toks.len();
            }
            if self.is_sym(i, '}') {
                return i + 1;
            }
            if self.is_sym(i, ';') {
                i += 1;
                continue;
            }
            let next = self.parse_member(i, decl, refs);
            i = next.max(i + 1);
        }
    }

    /// Skips the constants of an enum. Returns the index after the `;` that ends them, or the
    /// index of the closing `}` when there is no `;`.
    fn skip_enum_constants(&self, mut i: usize) -> usize {
        while i < self.toks.len() {
            if self.is_sym(i, ';') {
                return i + 1;
            }
            if self.is_sym(i, '}') {
                return i;
            }
            i = if self.is_sym(i, '(') {
                self.skip_balanced(i, '(', ')')
            } else if self.is_sym(i, '{') {
                self.skip_balanced(i, '{', '}')
            } else {
                i + 1
            };
        }
        i
    }

    /// Skips a nested type: everything up to the end of its braces.
    fn skip_nested_type(&self, mut i: usize) -> usize {
        while i < self.toks.len() {
            if self.is_sym(i, '{') {
                return self.skip_balanced(i, '{', '}');
            }
            if self.is_sym(i, ';') {
                return i + 1;
            }
            i = if self.is_sym(i, '(') {
                self.skip_balanced(i, '(', ')')
            } else {
                i + 1
            };
        }
        i
    }

    /// Whether the token at `i` starts a nested type declaration.
    fn starts_nested_type(&self, i: usize) -> bool {
        match self.ident(i) {
            Some("class" | "interface" | "enum") => true,
            Some("record") => {
                self.ident(i + 1).is_some() && (self.is_sym(i + 2, '(') || self.is_sym(i + 2, '<'))
            }
            _ => self.is_sym(i, '@') && self.is_word(i + 1, "interface"),
        }
    }

    /// Parses one member starting at `start`. Returns the index after it.
    fn parse_member(
        &mut self,
        start: usize,
        decl: &mut TypeDecl,
        refs: &mut Vec<TypeRef>,
    ) -> usize {
        let mut i = start;
        let mut modifiers: Vec<&str> = Vec::new();
        let mut annotations: Vec<String> = Vec::new();
        self.uses.clear();
        loop {
            if self.is_sym(i, '@') && !self.is_word(i + 1, "interface") {
                i = self.read_annotations(i, refs, Some(&mut annotations));
            } else if let Some(word) = self.ident(i).filter(|w| MODIFIERS.contains(w)) {
                modifiers.push(word);
                i += 1;
            } else if self.is_word(i, "non")
                && self.is_sym(i + 1, '-')
                && self.is_word(i + 2, "sealed")
            {
                i += 3;
            } else {
                break;
            }
        }
        let member_uses = self.uses.clone();
        if self.is_sym(i, '{') {
            // An initialiser block.
            let end = self.skip_balanced(i, '{', '}');
            self.scans.push(BodyScan {
                owner: None,
                key: None,
                params: Vec::new(),
                from: i,
                to: end,
            });
            return end;
        }
        if self.starts_nested_type(i) {
            return self.skip_nested_type(i);
        }
        if self.is_sym(i, '<') {
            match self.skip_angle(i) {
                Some(after) => i = after, // type parameters of a generic method
                None => return self.recover(i),
            }
        }
        let in_interface = matches!(decl.kind, ClassType::Interface | ClassType::Annotation);
        let visibility = visibility_of(&modifiers, in_interface);
        let is_static = modifiers.contains(&"static");

        // A constructor: the class name followed by `(`.
        if self.ident(i) == Some(decl.name.as_str()) && self.is_sym(i + 1, '(') {
            let (params, after) = self.parse_params(i + 1, Relation::Takes, refs);
            let end = self.finish_method(after, refs);
            self.scan_later(Some(&decl.name), &params, after, end);
            let head = MethodHead {
                name: &decl.name,
                signature: format!("{}({})", decl.name, params_text(&params)),
                visibility,
                is_static: false,
                constructor: true,
                is_abstract: false,
                annotations,
                return_type: String::new(),
                http: None,
                fallback_summary: String::new(),
            };
            decl.methods
                .push(self.method_decl(start, end, head, &params));
            return end;
        }
        // A compact record constructor (`Name { ... }`) is not listed.
        if self.ident(i) == Some(decl.name.as_str()) && self.is_sym(i + 1, '{') {
            let end = self.skip_balanced(i + 1, '{', '}');
            self.scan_later(Some(&decl.name), &[], i + 1, end);
            return end;
        }

        let Some(span) = self.read_type(i) else {
            return self.recover(i);
        };
        let Some(name) = self.ident(span.end) else {
            return self.recover(span.end);
        };
        let name_at = span.end;
        if self.is_sym(name_at + 1, '(') {
            self.use_type(&span, Relation::Returns, refs);
            let (params, after) = self.parse_params(name_at + 1, Relation::Takes, refs);
            let end = self.finish_method(after, refs);
            let ret = self.text(span.start, span.end);
            let has_body = end > 0 && self.is_sym(end - 1, '}');
            if has_body {
                self.scan_later(Some(name), &params, after, end);
            }
            let head = MethodHead {
                name,
                signature: format!("{name}({}): {ret}", params_text(&params)),
                visibility,
                is_static,
                constructor: false,
                is_abstract: !has_body && !is_static && !modifiers.contains(&"default"),
                annotations,
                return_type: ret,
                http: self.http_of(&member_uses, &self.class_prefix),
                fallback_summary: self.operation_summary(&member_uses),
            };
            decl.methods
                .push(self.method_decl(start, end, head, &params));
            return end;
        }
        self.use_type(&span, Relation::Holds, refs);
        let type_text = self.text(span.start, span.end);
        let head = FieldHead {
            visibility,
            is_static: is_static || in_interface,
            is_final: modifiers.contains(&"final") || in_interface,
            annotations,
        };
        let end = self.parse_field_declarators(name_at, &type_text, &head, decl);
        // The initialisers of the declarators may contain lambdas and anonymous classes.
        self.scan_later(None, &[], name_at, end);
        end
    }

    /// Remembers a body (and its parameters) to be scanned for calls.
    fn scan_later(&mut self, owner: Option<&str>, params_src: &[Param], from: usize, to: usize) {
        let params = params_src
            .iter()
            .map(|p| {
                let ty = if p.varargs {
                    None
                } else {
                    type_head(&p.type_text)
                };
                (p.name.clone(), ty)
            })
            .collect();
        let key = owner.map(|name| {
            let types: Vec<&str> = params_src.iter().map(|p| p.type_text.as_str()).collect();
            format!("{name}({})", types.join(","))
        });
        self.scans.push(BodyScan {
            owner: owner.map(str::to_string),
            key,
            params,
            from,
            to,
        });
    }

    /// Reads `a, b = 1, c[] = {...};` after a field's type. Returns the index after the `;`.
    fn parse_field_declarators(
        &self,
        mut i: usize,
        type_text: &str,
        head: &FieldHead,
        decl: &mut TypeDecl,
    ) -> usize {
        loop {
            let Some(name) = self.ident(i) else {
                return self.recover(i);
            };
            i += 1;
            let mut type_name = type_text.to_string();
            while self.is_sym(i, '[') && self.is_sym(i + 1, ']') {
                type_name.push_str("[]");
                i += 2;
            }
            decl.fields.push(Field {
                name: name.to_string(),
                type_name,
                visibility: head.visibility,
                is_static: head.is_static,
                is_final: head.is_final,
                annotations: head.annotations.clone(),
                ..Field::default()
            });
            // Skip an initialiser up to the `,` of the next declarator or the `;`.
            let mut depth = 0usize;
            while i < self.toks.len() {
                match self.toks[i].token {
                    Token::Symbol('(' | '{' | '[') => depth += 1,
                    Token::Symbol(')' | '}' | ']') => {
                        if depth == 0 {
                            return i; // the enclosing body ends: a field without `;`
                        }
                        depth = depth.saturating_sub(1);
                    }
                    Token::Symbol(';') if depth == 0 => return i + 1,
                    // A comma ends the declarator only when another one follows; commas in
                    // `new HashMap<String, Integer>()` do not.
                    Token::Symbol(',') if depth == 0 && self.starts_declarator(i + 1) => break,
                    _ => {}
                }
                i += 1;
            }
            if i >= self.toks.len() {
                return i;
            }
            i += 1; // the comma
        }
    }

    /// Whether `Name`, `Name =`, `Name,`, `Name;` or `Name[` starts at `i`.
    fn starts_declarator(&self, i: usize) -> bool {
        self.ident(i).is_some()
            && matches!(
                self.toks.get(i + 1).map(|t| t.token),
                Some(Token::Symbol('=' | ',' | ';' | '['))
            )
    }

    /// Reads a parameter list at `open` (the `(`). Types are recorded with `relation`.
    /// Returns the parameters and the index after the `)`.
    fn parse_params(
        &mut self,
        open: usize,
        relation: Relation,
        refs: &mut Vec<TypeRef>,
    ) -> (Vec<Param>, usize) {
        let close = self.skip_balanced(open, '(', ')');
        let mut params = Vec::new();
        let mut i = open + 1;
        while i + 1 < close {
            let mut annotations = Vec::new();
            i = self.read_annotations(i, refs, Some(&mut annotations));
            while self.is_word(i, "final") {
                i += 1;
            }
            let Some(span) = self.read_type(i) else { break };
            let mut j = span.end;
            let varargs = self.is_sym(j, '.') && self.is_sym(j + 1, '.') && self.is_sym(j + 2, '.');
            if varargs {
                j += 3;
            }
            let Some(name) = self.ident(j) else { break };
            self.use_type(&span, relation, refs);
            j += 1;
            let mut type_text = self.text(span.start, span.end);
            while self.is_sym(j, '[') && self.is_sym(j + 1, ']') {
                type_text.push_str("[]");
                j += 2;
            }
            params.push(Param {
                type_text,
                name: name.to_string(),
                varargs,
                annotations,
            });
            if self.is_sym(j, ',') {
                i = j + 1;
            } else {
                break;
            }
        }
        (params, close)
    }

    /// After the parameter list: `throws`, then a body, `;` or an annotation `default`.
    /// Returns the index after the method.
    fn finish_method(&mut self, after_params: usize, refs: &mut Vec<TypeRef>) -> usize {
        let mut j = after_params;
        while self.is_sym(j, '[') && self.is_sym(j + 1, ']') {
            j += 2;
        }
        if self.is_word(j, "throws") {
            j += 1;
            while let Some(span) = self.read_type(j) {
                self.use_type(&span, Relation::Throws, refs);
                j = span.end;
                if self.is_sym(j, ',') {
                    j += 1;
                } else {
                    break;
                }
            }
        }
        if self.is_word(j, "default") {
            return self.recover(j);
        }
        if self.is_sym(j, '{') {
            self.skip_balanced(j, '{', '}')
        } else if self.is_sym(j, ';') {
            j + 1
        } else {
            self.recover(j)
        }
    }

    /// The summary of the doc comment that sits directly before token `first`: after the
    /// previous token, before this one. Empty when there is none.
    fn doc_summary(&self, first: usize) -> String {
        let starts = self.toks[first].start;
        let previous_end = if first == 0 {
            0
        } else {
            self.toks[first - 1].end
        };
        self.docs
            .iter()
            .rev()
            .find(|&&(from, to)| from >= previous_end && to <= starts)
            .map(|&(from, to)| crate::extract::syntax::doc::javadoc_summary(&self.src[from..to]))
            .unwrap_or_default()
    }

    /// Builds the record of a method that spans tokens `start..end`.
    fn method_decl(
        &self,
        start: usize,
        end: usize,
        head: MethodHead,
        params: &[Param],
    ) -> MethodDecl {
        let end = end.min(self.toks.len()).max(start + 1);
        let line = self.line_of(start);
        let last_line = self.line_of(end - 1);
        let types: Vec<&str> = params.iter().map(|p| p.type_text.as_str()).collect();
        MethodDecl {
            name: head.name.to_string(),
            signature: head.signature,
            kind: MethodKind::default(),
            calls_self: Vec::new(),
            calls_self_in_loop: Vec::new(),
            complexity: Default::default(),
            summary: Some(self.doc_summary(start))
                .filter(|summary| !summary.is_empty())
                .unwrap_or(head.fallback_summary),
            http: head.http,
            trigger: None,
            request: None,
            visibility: head.visibility,
            is_static: head.is_static,
            constructor: head.constructor,
            is_abstract: head.is_abstract,
            annotations: head.annotations,
            return_type: head.return_type,
            line,
            lines: last_line - line + 1,
            key: format!("{}({})", head.name, types.join(",")),
            text: self.text(start, end),
            spans: Vec::new(),
            source: String::new(),
        }
    }
}

/// `Type name, Type... name` as written in a signature.
fn params_text(params: &[Param]) -> String {
    params
        .iter()
        .map(|p| {
            let dots = if p.varargs { "..." } else { "" };
            format!("{}{dots} {}", p.type_text, p.name)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The visibility from the modifiers. Members of interfaces are public unless stated.
fn visibility_of(modifiers: &[&str], in_interface: bool) -> Visibility {
    if modifiers.contains(&"public") {
        Visibility::Public
    } else if modifiers.contains(&"protected") {
        Visibility::Protected
    } else if modifiers.contains(&"private") {
        Visibility::Private
    } else if in_interface {
        Visibility::Public
    } else {
        Visibility::Package
    }
}

#[cfg(test)]
mod tests {
    //! Characterization tests of the token helpers, pinning what they do today.

    use super::*;
    use crate::extract::java::lexer::lex;

    /// Runs `check` on a parser over `src`.
    fn with_parser(src: &str, check: impl FnOnce(&Parser<'_>)) {
        let lexed = lex(src);
        let parser = Parser::new(src, &lexed.tokens, &lexed.docs);
        check(&parser);
    }

    #[test]
    fn skip_angle_returns_the_index_after_the_matching_angle() {
        // `<` 0, `A` 1, `,` 2, `B` 3, `<` 4, `C` 5, `>` 6, `>` 7, `x` 8.
        with_parser("<A, B<C>> x", |p| assert_eq!(p.skip_angle(0), Some(8)));
        // The `>` of `->` counts as a closing angle.
        with_parser("<A -> B> x", |p| assert_eq!(p.skip_angle(0), Some(4)));
    }

    #[test]
    fn skip_angle_gives_up_at_a_character_generics_cannot_hold() {
        for stop in [";", "{", "}", "(", ")", "="] {
            let src = format!("<A {stop} B> x");
            with_parser(&src, |p| assert_eq!(p.skip_angle(0), None, "{src}"));
        }
        // Running off the end.
        with_parser("<A, B", |p| assert_eq!(p.skip_angle(0), None));
    }

    #[test]
    fn after_dot_looks_at_one_token_only() {
        with_parser("a.b", |p| {
            assert!(p.after_dot(2));
            assert!(!p.after_dot(0));
        });
        // Unlike the Rust reader, a name after `..` is after a dot too.
        with_parser("a..b", |p| assert!(p.after_dot(3)));
    }

    #[test]
    fn line_of_clamps_past_the_end_to_the_last_token() {
        // With zero tokens `line_of` panics today; that case is not tested.
        for src in ["a\nb\n", "a\nb"] {
            with_parser(src, |p| {
                assert_eq!(p.line_of(0), 1, "{src:?}");
                assert_eq!(p.line_of(1), 2, "{src:?}");
                assert_eq!(p.line_of(2), 2, "one past the end, {src:?}");
                assert_eq!(p.line_of(99), 2, "far past the end, {src:?}");
            });
        }
    }

    #[test]
    fn text_joins_the_source_of_a_token_range_with_single_spaces() {
        // `to` past the last token panics today; that case is not tested.
        with_parser("a  +\n\t b", |p| {
            assert_eq!(p.text(0, 3), "a + b");
            assert_eq!(p.text(1, 2), "+");
            assert_eq!(p.text(2, 2), "");
            assert_eq!(p.text(3, 1), "");
        });
    }
}
