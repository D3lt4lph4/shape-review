//! The two hand-written tables the assembly labels classes and members with.
//!
//! - the class roles (`data/class-roles*.toml`): which annotations, supertypes and name endings
//!   tell what a class does in the application ("Service", "REST controller"...);
//! - the member kinds (`data/member-kinds.toml`): which annotations make a method an entry
//!   point and a field an injected dependency.

use crate::extract::contract::TypeDecl;
use anyhow::Result;
use serde::Deserialize;

/// One rule of the class roles table. Exactly one of the three conditions is normally set.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
struct ClassRule {
    /// Matches a class annotated with this simple name.
    annotation: Option<String>,
    /// Matches a class that extends or implements a type with this simple name.
    supertype: Option<String>,
    /// Matches a class whose name ends with this text.
    suffix: Option<String>,
    role: String,
}

impl ClassRule {
    fn matches(&self, decl: &TypeDecl) -> bool {
        let by_annotation = self
            .annotation
            .as_ref()
            .is_some_and(|a| decl.annotations.contains(a));
        let by_supertype = self
            .supertype
            .as_ref()
            .is_some_and(|s| decl.supertypes.contains(s));
        let by_suffix = self
            .suffix
            .as_ref()
            .is_some_and(|s| decl.name.ends_with(s.as_str()));
        by_annotation || by_supertype || by_suffix
    }
}

/// The class roles table: rules tried in file order, the first match gives the role.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct ClassRoles {
    #[serde(default)]
    rules: Vec<ClassRule>,
}

impl ClassRoles {
    /// Reads the table from TOML text.
    pub fn parse(text: &str) -> Result<ClassRoles> {
        Ok(toml::from_str(text)?)
    }

    /// The role of a class, or an empty string when no rule matches.
    pub fn role_for(&self, decl: &TypeDecl) -> String {
        self.rules
            .iter()
            .find(|rule| rule.matches(decl))
            .map(|rule| rule.role.clone())
            .unwrap_or_default()
    }
}

/// Annotations that decide the kind of a member, from `data/member-kinds.toml`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct MemberKinds {
    /// Methods with one of these are entry points (`endpoint`): request mappings, listeners...
    #[serde(default)]
    endpoint_annotations: Vec<String>,
    /// Fields with one of these are injected (`dependency`).
    #[serde(default)]
    injection_annotations: Vec<String>,
}

impl MemberKinds {
    /// Reads the table from TOML text.
    pub fn parse(text: &str) -> Result<MemberKinds> {
        Ok(toml::from_str(text)?)
    }

    /// Whether one of the annotations marks an entry point.
    pub fn is_entry_point(&self, annotations: &[String]) -> bool {
        annotations
            .iter()
            .any(|a| self.endpoint_annotations.contains(a))
    }

    /// Whether one of the annotations marks an injected field.
    pub fn is_injection(&self, annotations: &[String]) -> bool {
        annotations
            .iter()
            .any(|a| self.injection_annotations.contains(a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decl(name: &str, annotations: &[&str], supertypes: &[&str]) -> TypeDecl {
        TypeDecl {
            name: name.into(),
            annotations: annotations.iter().map(|s| (*s).into()).collect(),
            supertypes: supertypes.iter().map(|s| (*s).into()).collect(),
            ..TypeDecl::default()
        }
    }

    const CLASS_TABLE: &str = r#"
[[rules]]
annotation = "RestController"
role = "REST controller"

[[rules]]
annotation = "Service"
role = "Service"

[[rules]]
supertype = "JpaRepository"
role = "Repository"

[[rules]]
suffix = "Dto"
role = "DTO"
"#;

    #[test]
    fn class_role_by_annotation_supertype_and_suffix() {
        let roles = ClassRoles::parse(CLASS_TABLE).expect("valid table");
        assert_eq!(
            roles.role_for(&decl("A", &["RestController"], &[])),
            "REST controller"
        );
        assert_eq!(
            roles.role_for(&decl("B", &[], &["JpaRepository"])),
            "Repository"
        );
        assert_eq!(roles.role_for(&decl("OrderDto", &[], &[])), "DTO");
        assert_eq!(roles.role_for(&decl("Plain", &["Other"], &["Base"])), "");
    }

    #[test]
    fn first_matching_rule_in_file_order_wins() {
        let roles = ClassRoles::parse(CLASS_TABLE).expect("valid table");
        // Annotated `Service` and named `...Dto`: the annotation rule comes first.
        assert_eq!(roles.role_for(&decl("XDto", &["Service"], &[])), "Service");
        // A suffix rule is only the last resort.
        assert_eq!(
            roles.role_for(&decl("XDto", &[], &["JpaRepository"])),
            "Repository"
        );
    }

    #[test]
    fn broken_class_table_is_an_error() {
        assert!(ClassRoles::parse("[[rules]]\nannotation = 3").is_err());
    }

    #[test]
    fn member_kinds_table_lists_entry_points_and_injections() {
        let kinds = MemberKinds::parse(
            "endpoint_annotations = [\"GetMapping\"]
injection_annotations = [\"Autowired\"]",
        )
        .expect("valid table");
        assert!(kinds.is_entry_point(&["Other".to_string(), "GetMapping".to_string()]));
        assert!(!kinds.is_entry_point(&["Autowired".to_string()]));
        assert!(kinds.is_injection(&["Autowired".to_string()]));
        assert!(MemberKinds::parse("endpoint_annotations = 3").is_err());
    }
}
