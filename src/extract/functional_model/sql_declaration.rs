//! What a `.sql` file declares: its tables and its indexes.

/// Whether a `CREATE TABLE` or a `CREATE INDEX` at the start of a line declares `name`.
pub(super) fn declares_table_or_index(sql: &str, name: &str) -> bool {
    let mut line_start: usize = 0;
    for line in sql.split_inclusive('\n') {
        if declared_name(&sql[line_start..]) == Some(name) {
            return true;
        }
        line_start += line.len();
    }
    false
}

/// The name of the table or of the index that the statement at the start of `sql` creates.
fn declared_name(sql: &str) -> Option<&str> {
    let mut words = sql
        .split(|letter: char| letter.is_whitespace() || matches!(letter, '(' | ';'))
        .filter(|word: &&str| !word.is_empty())
        .peekable();
    words.next_if(|word: &&str| word.eq_ignore_ascii_case("CREATE"))?;
    words.next_if(|word: &&str| word.eq_ignore_ascii_case("UNIQUE"));
    words.next_if(|word: &&str| {
        word.eq_ignore_ascii_case("TABLE") || word.eq_ignore_ascii_case("INDEX")
    })?;
    for optional_word in ["IF", "NOT", "EXISTS"] {
        words.next_if(|word: &&str| word.eq_ignore_ascii_case(optional_word));
    }
    words.next()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIGRATION: &str = "-- payment: every payment; CREATE TABLE refund comes later.
CREATE TABLE payment (
    id BIGSERIAL PRIMARY KEY
);
CREATE UNIQUE INDEX
    IF NOT EXISTS payment_one_open ON payment ((true)) WHERE state = 'open';
create index payment_by_day on payment(day);
";

    #[test]
    fn a_table_and_an_index_are_declared() {
        for name in ["payment", "payment_one_open", "payment_by_day"] {
            assert!(declares_table_or_index(MIGRATION, name), "{name}");
        }
    }

    #[test]
    fn a_name_that_is_only_mentioned_is_not_declared() {
        for name in ["refund", "id", "state", "day", "payment_one", "CREATE", ""] {
            assert!(!declares_table_or_index(MIGRATION, name), "{name}");
        }
    }
}
