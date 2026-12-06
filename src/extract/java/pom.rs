//! Reads the libraries a Maven `pom.xml` depends on.

use anyhow::{Context, Result};

/// Returns `groupId:artifactId` for every `<dependency>` element of the pom, in file order.
///
/// A real XML parser is used, so dependencies inside comments are not counted. Elements are
/// compared by local name because poms normally declare a default XML namespace.
pub fn dependencies(xml: &str) -> Result<Vec<String>> {
    let doc = roxmltree::Document::parse(xml).context("the pom is not well-formed XML")?;
    Ok(doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "dependency")
        .filter_map(|dep| {
            let group = child_text(dep, "groupId")?;
            let artifact = child_text(dep, "artifactId")?;
            Some(format!("{group}:{artifact}"))
        })
        .collect())
}

/// The trimmed text of the child element called `name`, if there is one and it is not empty.
fn child_text<'a>(parent: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    parent
        .children()
        .find(|child| child.is_element() && child.tag_name().name() == name)
        .and_then(|child| child.text())
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dependencies_with_a_namespace_and_ignores_comments() {
        let xml = r#"<?xml version="1.0"?>
<project xmlns="http://maven.apache.org/POM/4.0.0">
  <dependencies>
    <dependency>
      <groupId>org.slf4j</groupId>
      <artifactId> slf4j-api </artifactId>
      <version>2.0.0</version>
    </dependency>
    <!-- <dependency><groupId>x</groupId><artifactId>y</artifactId></dependency> -->
    <dependency><groupId>only-group</groupId></dependency>
  </dependencies>
</project>"#;
        assert_eq!(dependencies(xml).expect("parses"), ["org.slf4j:slf4j-api"]);
    }

    #[test]
    fn a_dependency_is_never_written_with_a_path_source() {
        // A system-scoped dependency with a path is still `group:artifact`, so the `path:` rule
        // of `read_language` sees no pom library from a normal file.
        let xml = "<project><dependencies><dependency><groupId>g</groupId><artifactId>x</artifactId><scope>system</scope><systemPath>../lib/x.jar</systemPath></dependency><dependency><groupId>a</groupId><artifactId>b</artifactId></dependency></dependencies></project>";
        let found = dependencies(xml).expect("parses");
        assert_eq!(found, ["g:x", "a:b"]);
        assert!(found.iter().all(|l| !l.starts_with("path:")));
        // Only a group id that is literally `path` gives one (no Java build file declares a
        // crate, so the rule still drops nothing).
        let odd = "<project><dependency><groupId>path</groupId><artifactId>x</artifactId></dependency></project>";
        assert_eq!(dependencies(odd).expect("parses"), ["path:x"]);
    }

    #[test]
    fn broken_xml_is_an_error() {
        assert!(dependencies("<project><dependency>").is_err());
    }
}
