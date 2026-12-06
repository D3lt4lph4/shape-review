//! Cleaning of doc comments: the first sentence of a comment, as plain text, used as the summary
//! of a class, a method or a package. [`javadoc_summary`] reads the `/** ... */` form that Java
//! and TypeScript share (tags after `@`, `{@link}`, HTML); [`first_sentence`] cuts any text that
//! a reader has already cleaned, as the Rust reader does for its Markdown comments.

/// HTML tags that sit inside a sentence. They are removed without leaving a space; any other
/// tag (`<p>`, `<br>`, `<li>`...) becomes a space so that words do not stick together.
const INLINE_TAGS: &[&str] = &[
    "code", "b", "i", "em", "strong", "tt", "a", "span", "u", "small", "var", "kbd",
];

/// Returns the first sentence of the doc comment `raw` (the text from `/**` to `*/`), or an
/// empty string when there is no text before the first block tag.
pub fn javadoc_summary(raw: &str) -> String {
    let body = raw
        .trim_start_matches("/**")
        .trim_end_matches("*/")
        .to_string();
    // Drop the leading `*` of each line and stop at the first block tag (`@param`, `@author`...).
    let mut lines = Vec::new();
    for line in body.lines() {
        let line = line.trim().trim_start_matches('*').trim();
        if line.starts_with('@') {
            break;
        }
        lines.push(line);
    }
    let text = lines.join(" ");
    let text = replace_inline_tags(&text);
    let text = strip_html(&text);
    let text = text
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    first_sentence(&text)
}

/// Replaces `{@link X}` by `X`, `{@link X label}` by `label`, `{@code x}` by `x`, and any other
/// `{@tag text}` by its text.
fn replace_inline_tags(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("{@") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            // No closing brace: keep the text as it is.
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &after[..end];
        let (tag, argument) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
        let argument = argument.trim();
        let shown = match tag {
            "link" | "linkplain" => argument
                .split_once(char::is_whitespace)
                .map_or(argument, |(_, label)| label.trim()),
            _ => argument,
        };
        out.push_str(shown);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Removes `<...>` tags.
fn strip_html(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let Some(len) = rest[start..].find('>') else {
            break;
        };
        let tag = &rest[start + 1..start + len];
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_tag =
            !name.is_empty() && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
        if is_tag {
            out.push_str(&rest[..start]);
            if !INLINE_TAGS.contains(&name.as_str()) {
                out.push(' ');
            }
            rest = &rest[start + len + 1..];
        } else {
            // A lone `<` as in `a < b`: keep it.
            out.push_str(&rest[..start + 1]);
            rest = &rest[start + 1..];
        }
    }
    out.push_str(rest);
    out
}

/// Cuts at the first period that is followed by whitespace or the end of the text. The periods
/// of `e.g.` and `i.e.` do not count.
pub(crate) fn first_sentence(text: &str) -> String {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (n, &(at, c)) in chars.iter().enumerate() {
        if c != '.' {
            continue;
        }
        let ends = chars
            .get(n + 1)
            .is_none_or(|&(_, next)| next.is_whitespace());
        let before = &text[..at];
        let abbreviation = before.ends_with("e.g") || before.ends_with("i.e");
        if ends && !abbreviation {
            return text[..=at].to_string();
        }
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_sentence_of_a_plain_comment() {
        let raw = "/**\n * Handles payments. It also sends mail.\n *\n * @author me\n */";
        assert_eq!(javadoc_summary(raw), "Handles payments.");
    }

    #[test]
    fn sentence_continues_over_lines() {
        let raw = "/** Handles the\n * payments of a customer\n * and more. Next. */";
        assert_eq!(
            javadoc_summary(raw),
            "Handles the payments of a customer and more."
        );
    }

    #[test]
    fn link_and_code_tags_are_unwrapped() {
        let raw = "/** Uses {@link Foo} and {@link Bar#run the runner} with {@code x < 3}. */";
        assert_eq!(javadoc_summary(raw), "Uses Foo and the runner with x < 3.");
    }

    #[test]
    fn html_tags_and_entities_are_removed() {
        let raw = "/** <p>Reads <b>all</b> the <code>Foo</code>s &amp; more.</p><p>Second.</p> */";
        assert_eq!(javadoc_summary(raw), "Reads all the Foos & more.");
    }

    #[test]
    fn stops_at_block_tag_without_period() {
        let raw = "/**\n * A thing without a period\n * @param x the x\n */";
        assert_eq!(javadoc_summary(raw), "A thing without a period");
    }

    #[test]
    fn only_tags_gives_an_empty_summary() {
        assert_eq!(javadoc_summary("/**\n * @deprecated\n */"), "");
    }

    #[test]
    fn abbreviations_and_decimals_do_not_end_the_sentence() {
        assert_eq!(
            javadoc_summary("/** Maps things, e.g. users, to ids. Done. */"),
            "Maps things, e.g. users, to ids."
        );
        assert_eq!(
            javadoc_summary("/** Version 1.5 of it. */"),
            "Version 1.5 of it."
        );
    }

    #[test]
    fn period_at_the_end_of_the_text_counts() {
        assert_eq!(javadoc_summary("/** Short.*/"), "Short.");
    }
}
