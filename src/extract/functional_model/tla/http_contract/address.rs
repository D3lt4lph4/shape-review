//! The address and the query that the name of an element gives: `syncRuns` is at `/api/sync-runs`, and
//! its selection `LatestSyncRun` at the query `only=latest-sync-run` of that address.

const ADDRESS_START: &str = "/api/";
/// What stands for the id of one member of a collection.
const MEMBER_ID: &str = "/{id}";
/// What the query that asks for a selection starts with.
const ONLY: &str = "only=";

pub fn address_of(element_name: &str) -> String {
    format!(
        "{ADDRESS_START}{}",
        in_lower_case_with_hyphens(element_name)
    )
}

/// Where one member of a collection is.
pub fn address_of_member(collection_name: &str) -> String {
    format!("{}{MEMBER_ID}", address_of(collection_name))
}

/// What asks the address of a variable for this selection of it.
pub fn query_of_selection(selection_name: &str) -> String {
    format!("{ONLY}{}", in_lower_case_with_hyphens(selection_name))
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
    use super::{address_of, address_of_member, query_of_selection};

    #[test]
    fn each_word_of_a_name_is_told_by_a_hyphen() {
        assert_eq!(address_of("loans"), "/api/loans");
        assert_eq!(address_of("syncRuns"), "/api/sync-runs");
        assert_eq!(address_of("LoanDueDays"), "/api/loan-due-days");
        assert_eq!(address_of("top10Books"), "/api/top10-books");
    }

    #[test]
    fn a_member_is_told_by_its_id_and_a_selection_by_a_query() {
        assert_eq!(address_of_member("syncRuns"), "/api/sync-runs/{id}");
        assert_eq!(query_of_selection("LatestSyncRun"), "only=latest-sync-run");
    }

    #[test]
    fn a_row_of_capitals_is_one_word() {
        assert_eq!(address_of("GitlabURLOfLine"), "/api/gitlab-url-of-line");
        assert_eq!(address_of("lineURL"), "/api/line-url");
    }
}
