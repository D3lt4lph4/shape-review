//! What shape keeps in its database (`crate::hosting::db`), on top of the types of
//! `crate::hosting::settings`: the settings and the last sync result of each repository
//! ([`settings`]), the sealed token of each platform ([`tokens`]), the reader's marks and notes
//! ([`marks`]), the accounts that have signed in and the sign-in settings of the page
//! ([`accounts`]), and the one-time import of the files they were kept in before ([`import`]).

pub mod accounts;
pub mod import;
pub mod marks;
pub mod settings;
pub mod tokens;

#[cfg(test)]
mod tests;

/// A schema of its own in the test database and the database handle working in it, for the unit
/// tests. Keep the schema as long as the handle: it is dropped with it.
#[cfg(test)]
pub(crate) fn test_db(
    label: &str,
) -> (
    crate::hosting::db::test_db::TestSchema,
    crate::hosting::db::Db,
) {
    let schema = crate::hosting::db::test_db::TestSchema::new(label);
    let db = crate::hosting::db::Db::connect(schema.url(), std::time::Duration::from_secs(10))
        .expect("connects to the test schema");
    (schema, db)
}
