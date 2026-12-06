//! Sign-in in the database: the accounts that have signed in (table `account`), listed oldest
//! first, and the sign-in settings chosen on the settings page (table `auth_settings`).
//!
//! The settings are kept as the JSON object the page sends; `crate::service::auth::settings`
//! checks them, before writing and again when reading. The client secret is never kept here: it
//! only comes from the environment.

use crate::hosting::db::Db;
use anyhow::Result;
use postgres::GenericClient;
use serde::Serialize;
use serde_json::Value;

/// One account that has signed in, for the settings page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Account {
    pub name: String,
    pub admin: bool,
    /// When it last signed in, ISO 8601 UTC.
    pub last: String,
}

/// The accounts, each with its id at the provider (the token's `sub`), oldest first.
pub fn list(client: &mut impl GenericClient) -> Result<Vec<(String, Account)>> {
    Ok(client
        .query(
            "SELECT sub, name, admin, last FROM account ORDER BY position",
            &[],
        )?
        .iter()
        .map(|row| {
            let account = Account {
                name: row.get(1),
                admin: row.get(2),
                last: row.get(3),
            };
            (row.get(0), account)
        })
        .collect())
}

/// Adds `account` as the newest, or makes it the newest with what it has now, in the caller's
/// transaction.
pub fn add(client: &mut impl GenericClient, sub: &str, account: &Account) -> Result<()> {
    client.execute(
        "INSERT INTO account (sub, name, admin, last) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (sub) DO UPDATE SET position = EXCLUDED.position, name = EXCLUDED.name, \
         admin = EXCLUDED.admin, last = EXCLUDED.last",
        &[&sub, &account.name, &account.admin, &account.last],
    )?;
    Ok(())
}

/// Notes that `sub` has signed in as `account`, in one transaction: it becomes the newest, and
/// only the newest `kept` accounts are kept.
pub fn seen(db: &Db, sub: &str, account: &Account, kept: usize) -> Result<()> {
    let kept = i64::try_from(kept)?;
    db.transaction(|transaction| {
        add(transaction, sub, account)?;
        transaction.execute(
            "DELETE FROM account WHERE position <= \
             (SELECT position FROM account ORDER BY position DESC OFFSET $1 LIMIT 1)",
            &[&kept],
        )?;
        Ok(())
    })
}

/// The sign-in settings chosen on the page, as kept; `None` when none were.
pub fn settings(client: &mut impl GenericClient) -> Result<Option<Value>> {
    Ok(client
        .query_opt("SELECT settings FROM auth_settings", &[])?
        .map(|row| row.get(0)))
}

/// Keeps `settings` (a JSON object, checked by the caller) as the sign-in settings chosen on the
/// page, in place of those kept before.
pub fn set_settings(client: &mut impl GenericClient, settings: &Value) -> Result<()> {
    client.execute(
        "INSERT INTO auth_settings (settings) VALUES ($1) \
         ON CONFLICT (only_row) DO UPDATE SET settings = EXCLUDED.settings",
        &[settings],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::state::test_db;
    use serde_json::json;

    fn account(name: &str, admin: bool, last: &str) -> Account {
        Account {
            name: name.into(),
            admin,
            last: last.into(),
        }
    }

    fn subs(db: &Db) -> Vec<String> {
        list(&mut *db.conn().unwrap())
            .unwrap()
            .into_iter()
            .map(|(sub, _)| sub)
            .collect()
    }

    #[test]
    fn an_account_signing_in_again_becomes_the_newest() {
        let (_schema, db) = test_db("accounts");
        assert!(list(&mut *db.conn().unwrap()).unwrap().is_empty());
        for (sub, name) in [("u-2", "bob"), ("u-1", "ann"), ("u-3", "eve")] {
            seen(&db, sub, &account(name, false, "2026-12-06T08:00:00Z"), 10).unwrap();
        }
        assert_eq!(subs(&db), ["u-2", "u-1", "u-3"]);
        let bob = account("bob", true, "2026-12-06T09:00:00Z");
        seen(&db, "u-2", &bob, 10).unwrap();
        let listed = list(&mut *db.conn().unwrap()).unwrap();
        assert_eq!(subs(&db), ["u-1", "u-3", "u-2"]);
        assert_eq!(listed[2], ("u-2".to_string(), bob));
        assert_eq!(listed[0].1, account("ann", false, "2026-12-06T08:00:00Z"));
    }

    #[test]
    fn only_the_newest_accounts_are_kept() {
        let (_schema, db) = test_db("accounts-kept");
        for i in 0..7 {
            seen(&db, &format!("u-{i}"), &account("x", false, ""), 5).unwrap();
        }
        assert_eq!(subs(&db), ["u-2", "u-3", "u-4", "u-5", "u-6"]);
        // Signing in again saves an old one from the next trim.
        seen(&db, "u-2", &account("x", false, ""), 5).unwrap();
        seen(&db, "u-7", &account("x", false, ""), 5).unwrap();
        assert_eq!(subs(&db), ["u-4", "u-5", "u-6", "u-2", "u-7"]);
    }

    #[test]
    fn the_settings_of_the_page_are_one_row() {
        let (schema, db) = test_db("auth-settings");
        assert_eq!(settings(&mut *db.conn().unwrap()).unwrap(), None);
        let first = json!({ "issuer": "http://x/realms/a", "clientId": "c", "adminRole": "r", "sessionHours": 8 });
        set_settings(&mut *db.conn().unwrap(), &first).unwrap();
        assert_eq!(settings(&mut *db.conn().unwrap()).unwrap(), Some(first));
        let second = json!({ "issuer": "http://x/realms/b", "clientId": "c", "adminRole": "r", "sessionHours": 24 });
        set_settings(&mut *db.conn().unwrap(), &second).unwrap();
        assert_eq!(settings(&mut *db.conn().unwrap()).unwrap(), Some(second));
        let rows: i64 = schema
            .client()
            .query_one("SELECT count(*) FROM auth_settings", &[])
            .unwrap()
            .get(0);
        assert_eq!(rows, 1);
        // Anything but an object is refused by the table.
        assert!(set_settings(&mut *db.conn().unwrap(), &json!([1])).is_err());
    }
}
