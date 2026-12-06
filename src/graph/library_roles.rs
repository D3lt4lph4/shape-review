//! The library roles table (`data/library-roles.toml`): which libraries do the same job. Two
//! libraries that share a role and are both present at head are reported as an overlap.

use crate::extract::Snapshot;
use crate::model::Overlap;
use anyhow::Result;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Role name to the `groupId:artifactId` of libraries that do that job.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Roles {
    /// A `BTreeMap` keeps the roles sorted by name, so the output is stable.
    roles: BTreeMap<String, Vec<String>>,
}

impl Roles {
    /// Reads the table from TOML text.
    pub fn parse(text: &str) -> Result<Roles> {
        Ok(toml::from_str(text)?)
    }

    /// Every role done by two or more of the given libraries (`groupId:artifactId`).
    pub fn overlaps(&self, present: &BTreeSet<String>) -> Vec<Overlap> {
        self.roles
            .iter()
            .filter_map(|(role, candidates)| {
                // Collecting into a set sorts the ids and drops a library listed twice.
                let found: BTreeSet<&String> =
                    candidates.iter().filter(|c| present.contains(*c)).collect();
                (found.len() >= 2).then(|| Overlap {
                    role: role.clone(),
                    libraries: found.into_iter().map(|c| format!("lib:{c}")).collect(),
                    used_in: BTreeMap::new(),
                })
            })
            .collect()
    }

    /// The overlaps among the libraries of `snapshot`, each saying which packages use each of
    /// its libraries.
    pub fn overlaps_in(&self, snapshot: &Snapshot) -> Vec<Overlap> {
        let mut overlaps = self.overlaps(&snapshot.libraries);
        for overlap in &mut overlaps {
            for id in &overlap.libraries {
                let coords = id.strip_prefix("lib:").unwrap_or(id);
                let packages =
                    crate::extract::assemble::libraries::packages_using(snapshot, coords);
                overlap.used_in.insert(id.clone(), packages);
            }
        }
        overlaps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = r#"
[roles]
"HTTP client" = ["org.apache.httpcomponents:httpclient", "com.squareup.okhttp3:okhttp"]
"Logging" = ["org.slf4j:slf4j-api", "ch.qos.logback:logback-classic"]
"#;

    fn libs(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn only_roles_with_two_present_libraries_overlap() {
        let roles = Roles::parse(TABLE).expect("valid table");
        let present = libs(&[
            "org.apache.httpcomponents:httpclient",
            "com.squareup.okhttp3:okhttp",
            "org.slf4j:slf4j-api",
        ]);
        let overlaps = roles.overlaps(&present);
        assert_eq!(overlaps.len(), 1);
        assert_eq!(overlaps[0].role, "HTTP client");
        assert_eq!(
            overlaps[0].libraries,
            [
                "lib:com.squareup.okhttp3:okhttp",
                "lib:org.apache.httpcomponents:httpclient"
            ]
        );
    }

    #[test]
    fn an_overlap_says_which_packages_use_each_library() {
        let roles = Roles::parse(TABLE).expect("valid table");
        let mut snap = Snapshot {
            libraries: libs(&[
                "org.apache.httpcomponents:httpclient",
                "com.squareup.okhttp3:okhttp",
            ]),
            ..Snapshot::default()
        };
        for (fqn, package) in [("a.web.Client", "a.web"), ("a.jobs.Poll", "a.jobs")] {
            snap.classes.insert(
                fqn.into(),
                crate::extract::ClassInfo {
                    fqn: fqn.into(),
                    package: package.into(),
                    ..Default::default()
                },
            );
        }
        snap.uses
            .insert(("a.web.Client".into(), "com.squareup.okhttp3:okhttp".into()));
        snap.uses
            .insert(("a.jobs.Poll".into(), "com.squareup.okhttp3:okhttp".into()));
        let overlaps = roles.overlaps_in(&snap);
        assert_eq!(
            overlaps[0].used_in["lib:com.squareup.okhttp3:okhttp"],
            ["pkg:a.jobs", "pkg:a.web"]
        );
        assert!(overlaps[0].used_in["lib:org.apache.httpcomponents:httpclient"].is_empty());
    }

    #[test]
    fn empty_table_has_no_overlaps() {
        assert!(Roles::default().overlaps(&libs(&["a:b"])).is_empty());
    }

    #[test]
    fn broken_table_is_an_error() {
        assert!(Roles::parse("roles = 3").is_err());
    }
}
