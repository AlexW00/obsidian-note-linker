use std::convert::TryFrom;
use std::ops::Add;

use fancy_regex::{escape, Regex};

use crate::rs::matching::link_match::LinkMatch;
use crate::rs::matching::regex_match::RegexMatch;
use crate::rs::note::note::Note;
use crate::rs::text::text_util::create_string_with_n_characters;
use crate::rs::util::wasm_util::log;
use crate::LinkFinderResult;

type LinkFinder = Regex;

/// A match of a link in a note.
struct LinkFinderMatchingResult<'m> {
    regex_matches: Vec<RegexMatch>,
    note: &'m Note,
    target_note: &'m Note,
}

impl<'m> LinkFinderMatchingResult<'m> {
    fn find_matches(note: &'m mut Note, target_note: &'m Note) -> Self {
        let sanitized_content = sanitize_latex_snippets(note.get_sanitized_content());

        // build the regex
        let regex_matches: Vec<RegexMatch> = build_link_finder(target_note)
            // find all matches
            .captures_iter(&sanitized_content)
            // map the results to a vector of RegexMatch
            .filter_map(|capture_result| match capture_result {
                Ok(captures) => RegexMatch::try_from(captures).ok(),
                _ => None,
            })
            .collect();

        LinkFinderMatchingResult {
            regex_matches,
            note,
            target_note,
        }
    }
}

fn sanitize_latex_snippets(content: &str) -> String {
    let mut sanitized_content = String::with_capacity(content.len());
    let mut current_index = 0;
    let bytes = content.as_bytes();

    while current_index < bytes.len() {
        if bytes[current_index] == b'$' && !is_escaped(bytes, current_index) {
            let delimiter_len =
                if current_index + 1 < bytes.len() && bytes[current_index + 1] == b'$' {
                    2
                } else {
                    1
                };

            if let Some(end_index) =
                find_latex_end_delimiter(content, current_index + delimiter_len, delimiter_len)
            {
                let ignored_end = end_index + delimiter_len;
                sanitized_content.push_str(&create_string_with_n_characters(
                    ignored_end - current_index,
                    '_',
                ));
                current_index = ignored_end;
                continue;
            }
        }

        let next_index = next_char_boundary(content, current_index);
        sanitized_content.push_str(&content[current_index..next_index]);
        current_index = next_index;
    }

    sanitized_content
}

fn find_latex_end_delimiter(
    content: &str,
    start_index: usize,
    delimiter_len: usize,
) -> Option<usize> {
    let bytes = content.as_bytes();
    let mut current_index = start_index;

    while current_index < bytes.len() {
        if delimiter_len == 1 && bytes[current_index] == b'\n' {
            return None;
        }

        if bytes[current_index] == b'$' && !is_escaped(bytes, current_index) {
            if delimiter_len == 1 {
                return Some(current_index);
            }

            if current_index + 1 < bytes.len() && bytes[current_index + 1] == b'$' {
                return Some(current_index);
            }
        }

        current_index = next_char_boundary(content, current_index);
    }

    None
}

fn is_escaped(bytes: &[u8], index: usize) -> bool {
    let mut backslash_count = 0;
    let mut current_index = index;

    while current_index > 0 && bytes[current_index - 1] == b'\\' {
        backslash_count += 1;
        current_index -= 1;
    }

    backslash_count % 2 == 1
}

fn next_char_boundary(content: &str, current_index: usize) -> usize {
    content[current_index..]
        .chars()
        .next()
        .map(|c| current_index + c.len_utf8())
        .unwrap_or(content.len())
}

/// Creates a vec of LinkMatch from a LinkFinderMatchingResult.
impl<'m> Into<Vec<LinkMatch>> for LinkFinderMatchingResult<'m> {
    fn into(self) -> Vec<LinkMatch> {
        let note: &Note = self.note;
        let target_note: &Note = self.target_note;
        let text_link_matches: Vec<LinkMatch> = self
            .regex_matches
            .into_iter()
            .map(|regex_match: RegexMatch| {
                LinkMatch::new_from_match(&regex_match, note, target_note)
            })
            .collect();
        text_link_matches
    }
}

/// Constructs a Regex string that matches any of the provided strings.
fn concat_as_regex_string(strings: &[String]) -> String {
    strings
        .iter()
        .enumerate()
        .fold("".to_string(), |prev, (index, current)| {
            return if index == 0 {
                format!("(\\b{}\\b)", current)
            } else {
                format!("{}|(\\b{}\\b)", prev, current)
            };
        })
        .add("")
}

/// Constructs a LinkFinder for the provided target note.
fn build_link_finder(target_note: &Note) -> LinkFinder {
    let mut escaped_search_strings: Vec<String> = target_note
        .aliases_vec()
        .iter()
        .map(|alias| escape(alias).to_string())
        .collect();
    let escaped_title = escape(&*target_note.title()).to_string();
    escaped_search_strings.push(escaped_title);

    // Sort by length (desc) to prioritize longer matches when alternatives overlap
    escaped_search_strings.sort_by(|a, b| b.len().cmp(&a.len()));

    let regex_string = concat_as_regex_string(&escaped_search_strings);
    //log(&format!("Regex string: {}", regex_string));

    // "(?i)" makes the expression case insensitive
    Regex::new(&*format!(r"(?i){}", regex_string)).unwrap()
}

/// Finds all link candidates in the provided note.
fn find_link_matches(target_note: &Note, note_to_check: &mut Note) -> Option<Vec<LinkMatch>> {
    if !&target_note.title().eq(&note_to_check.title()) {
        let link_finder_match = LinkFinderMatchingResult::find_matches(note_to_check, target_note);
        let link_matches: Vec<LinkMatch> = link_finder_match.into();
        return Some(link_matches);
    }
    None
}

/// Merges the provided link match into the existing list of link matches.
/// If the link match is already in the list, it is merged with the existing link match.
/// If the link match is not in the list, it is added to the list.
fn merge_link_match_into_link_matches(
    mut merged_link_matches: Vec<LinkMatch>,
    link_match: LinkMatch,
) -> Vec<LinkMatch> {
    // Find an existing match that starts at the same character position
    let index = merged_link_matches
        .iter()
        .position(|m: &LinkMatch| m.position().start() == link_match.position().start());

    if let Some(index) = index {
        // For same-start matches, prefer the one that covers more characters
        if link_match.position().end() > merged_link_matches[index].position().end() {
            // New match is longer: make it the primary span and pull in old candidates
            let mut new_link_match = link_match;
            new_link_match.merge_link_target_candidates(merged_link_matches[index].clone());
            merged_link_matches[index] = new_link_match;
        } else {
            // Existing match is longer or equal: keep its span, just add new candidates
            merged_link_matches[index].merge_link_target_candidates(link_match);
        }
    } else {
        // No same-start match yet: add as a new entry
        merged_link_matches.push(link_match);
    }
    merged_link_matches
}

/// Complete function that finds all link candidates in the provided note.
pub fn find_links(
    note_to_check: &mut Note,
    target_note_candidates: &[Note],
) -> Option<LinkFinderResult> {
    let link_matches: Vec<LinkMatch> = target_note_candidates
        .iter()
        .filter_map(|target_note: &Note| find_link_matches(target_note, note_to_check))
        .flatten()
        .fold(Vec::new(), merge_link_match_into_link_matches);

    if !link_matches.is_empty() {
        return Some(LinkFinderResult::new(note_to_check.clone(), link_matches));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::sanitize_latex_snippets;

    #[test]
    fn sanitizes_inline_latex() {
        let content = "before $Target + x$ after Target";

        let sanitized_content = sanitize_latex_snippets(content);

        assert_eq!("before ____________ after Target", sanitized_content);
        assert_eq!(content.len(), sanitized_content.len());
    }

    #[test]
    fn sanitizes_multiline_display_latex() {
        let content = "before $$\nTarget + x\n$$ after Target";

        let sanitized_content = sanitize_latex_snippets(content);

        assert_eq!("before ________________ after Target", sanitized_content);
        assert_eq!(content.len(), sanitized_content.len());
    }

    #[test]
    fn keeps_escaped_dollars() {
        let content = r"before \$Target$ after Target";

        let sanitized_content = sanitize_latex_snippets(content);

        assert_eq!(content, sanitized_content);
    }

    #[test]
    fn keeps_unclosed_inline_latex() {
        let content = "before $Target after Target";

        let sanitized_content = sanitize_latex_snippets(content);

        assert_eq!(content, sanitized_content);
    }
}
