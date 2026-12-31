//! The address that the name of an element gives: `syncRuns` is at `/api/sync-runs`.

use crate::extract::functional_model::tla::aggregates::HeldAggregates;

const ADDRESS_START: &str = "/api/";
/// What stands for the id of one member of a collection.
const MEMBER_ID: &str = "/{id}";

pub fn address_of(element_name: &str) -> String {
    format!(
        "{ADDRESS_START}{}",
        in_lower_case_with_hyphens(element_name)
    )
}

/// Where a variable is read: a collection is read one member at a time.
pub fn reading_address_of_variable(variable_name: &str, held_aggregates: HeldAggregates) -> String {
    let address: String = address_of(variable_name);
    match held_aggregates {
        HeldAggregates::One => address,
        HeldAggregates::Collection => format!("{address}{MEMBER_ID}"),
    }
}

fn in_lower_case_with_hyphens(name: &str) -> String {
    let signs: Vec<char> = name.chars().collect();
    let mut written: String = String::new();
    for (index, sign) in signs.iter().enumerate() {
        if starts_word(&signs, index) {
            written.push('-');
        }
        written.push(sign.to_ascii_lowercase());
    }
    written
}

/// Whether a word after the first one starts at `index`. A row of capitals is one word, without the
/// last of them when a small letter follows it: `GitlabURLOfLine` is `Gitlab`, `URL`, `Of`, `Line`.
fn starts_word(signs: &[char], index: usize) -> bool {
    if index == 0 || !signs[index].is_ascii_uppercase() {
        return false;
    }
    let previous: char = signs[index - 1];
    let is_before_small_letter: bool = signs
        .get(index + 1)
        .is_some_and(|next: &char| next.is_ascii_lowercase());
    previous.is_ascii_lowercase()
        || previous.is_ascii_digit()
        || (previous.is_ascii_uppercase() && is_before_small_letter)
}

#[cfg(test)]
mod tests {
    use super::address_of;

    #[test]
    fn each_word_of_a_name_is_told_by_a_hyphen() {
        assert_eq!(address_of("loans"), "/api/loans");
        assert_eq!(address_of("syncRuns"), "/api/sync-runs");
        assert_eq!(address_of("LoanDueDays"), "/api/loan-due-days");
        assert_eq!(address_of("top10Books"), "/api/top10-books");
    }

    #[test]
    fn a_row_of_capitals_is_one_word() {
        assert_eq!(address_of("GitlabURLOfLine"), "/api/gitlab-url-of-line");
        assert_eq!(address_of("lineURL"), "/api/line-url");
    }
}
