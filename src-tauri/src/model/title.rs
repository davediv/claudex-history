//! The one rule that names a session, shared by every source (D-76).

use serde::{Deserialize, Serialize};

/// The longest title made from a prompt, in characters, ellipsis included.
pub const TITLE_MAX_CHARS: usize = 80;

/// What a session could be called, as its reader found it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TitleCandidates {
    /// The title the person gave the session, the last one recorded (D-09).
    pub custom: Option<String>,
    /// The title the source generated for it, the last one recorded (D-09, D-14).
    pub generated: Option<String>,
    /// The first prompt the person typed, as typed.
    pub first_prompt: Option<String>,
}

impl TitleCandidates {
    /// The session's title: its custom title, else the title its source
    /// generated, else its first typed prompt shortened to
    /// [`TITLE_MAX_CHARS`] (D-76). Each is put on one line and a blank one is
    /// passed over; `None` when every candidate is missing or blank.
    pub fn title(&self) -> Option<String> {
        non_blank_line(self.custom.as_deref(), usize::MAX)
            .or_else(|| non_blank_line(self.generated.as_deref(), usize::MAX))
            .or_else(|| non_blank_line(self.first_prompt.as_deref(), TITLE_MAX_CHARS))
    }

    /// Folds in the candidates a later read of the same session found: a later
    /// title replaces an earlier one, and the first prompt stays the first.
    pub fn merge(&mut self, later: TitleCandidates) {
        self.custom = later.custom.or(self.custom.take());
        self.generated = later.generated.or(self.generated.take());
        self.first_prompt = self.first_prompt.take().or(later.first_prompt);
    }
}

/// `text` put on one line by [`one_line`], or `None` when it is missing or
/// blank.
pub fn non_blank_line(text: Option<&str>, max_chars: usize) -> Option<String> {
    text.map(|text| one_line(text, max_chars))
        .filter(|line| !line.is_empty())
}

/// `text` on one line: every run of whitespace, line breaks included, becomes
/// a single space. Text longer than `max_chars` characters is cut to fit,
/// ellipsis included, at the last word boundary when one falls in the second
/// half of what is kept, and mid-word otherwise.
pub fn one_line(text: &str, max_chars: usize) -> String {
    // Join the words with single spaces, stopping once past `max_chars`
    // characters: everything after that would be cut anyway.
    let mut line = String::new();
    let mut chars = 0;
    for word in text.split_whitespace() {
        if chars > max_chars {
            break;
        }
        if !line.is_empty() {
            line.push(' ');
            chars += 1;
        }
        line.push_str(word);
        chars += word.chars().count();
    }
    if chars <= max_chars {
        return line;
    }
    let Some(keep) = max_chars.checked_sub(1) else {
        return String::new();
    };
    // The byte index where the first `keep` characters end.
    let end = line
        .char_indices()
        .nth(keep)
        .map_or(line.len(), |(index, _)| index);
    let head = &line[..end];
    let head = if line[end..].starts_with(' ') {
        head
    } else {
        match head.rfind(' ') {
            Some(space) if head[..space].chars().count() >= keep / 2 => &head[..space],
            _ => head,
        }
    };
    format!("{}…", head.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidates(
        custom: Option<&str>,
        generated: Option<&str>,
        first_prompt: Option<&str>,
    ) -> TitleCandidates {
        TitleCandidates {
            custom: custom.map(str::to_owned),
            generated: generated.map(str::to_owned),
            first_prompt: first_prompt.map(str::to_owned),
        }
    }

    #[test]
    fn the_custom_title_comes_first() {
        let titles = candidates(Some("Auth loop fix"), Some("Fix redirect"), Some("help"));
        assert_eq!(titles.title().as_deref(), Some("Auth loop fix"));
    }

    #[test]
    fn the_generated_title_when_there_is_no_custom_title() {
        let titles = candidates(None, Some("Fix redirect loop"), Some("help"));
        assert_eq!(titles.title().as_deref(), Some("Fix redirect loop"));
    }

    #[test]
    fn the_first_typed_prompt_shortened_when_there_is_no_title() {
        let prompt = "the login page keeps redirecting to /auth\n\nafter I sign in, \
                      and every test in the auth suite now fails with a timeout on CI";
        let title = candidates(None, None, Some(prompt)).title().unwrap();
        assert_eq!(
            title,
            "the login page keeps redirecting to /auth after I sign in, and every test in…"
        );
        assert!(title.chars().count() <= TITLE_MAX_CHARS);
    }

    #[test]
    fn a_short_first_prompt_is_kept_whole() {
        let titles = candidates(None, None, Some("  fix the\nbuild  "));
        assert_eq!(titles.title().as_deref(), Some("fix the build"));
    }

    #[test]
    fn no_title_without_candidates() {
        assert_eq!(TitleCandidates::default().title(), None);
        assert_eq!(candidates(Some(" "), Some("\n\t"), Some("")).title(), None);
    }

    #[test]
    fn blank_candidates_are_passed_over() {
        let titles = candidates(Some("   "), Some("\n"), Some("what changed?"));
        assert_eq!(titles.title().as_deref(), Some("what changed?"));
    }

    #[test]
    fn titles_are_put_on_one_line_but_not_shortened() {
        let long = "word ".repeat(40);
        let titles = candidates(Some(&format!("{long}\nend")), None, None);
        let title = titles.title().unwrap();
        assert!(!title.contains('\n'));
        assert!(title.ends_with("word end"));
        assert!(title.chars().count() > TITLE_MAX_CHARS);
    }

    #[test]
    fn one_line_cuts_a_long_word_mid_word() {
        assert_eq!(one_line("abcdefghij", 5), "abcd…");
        assert_eq!(one_line("ab cdefghijklmnop", 10), "ab cdefgh…");
    }

    #[test]
    fn one_line_keeps_a_word_that_ends_at_the_cut() {
        assert_eq!(one_line("hello world again", 12), "hello world…");
    }

    #[test]
    fn one_line_counts_characters_not_bytes() {
        let line = one_line(&"é".repeat(10), 4);
        assert_eq!(line, "ééé…");
        assert_eq!(one_line("日本語のテキスト", 8), "日本語のテキスト");
    }

    #[test]
    fn one_line_with_no_room_is_empty() {
        assert_eq!(one_line("anything", 0), "");
        assert_eq!(one_line("anything", 1), "…");
    }

    #[test]
    fn later_titles_replace_earlier_ones_but_the_first_prompt_stays() {
        let mut titles = candidates(Some("Old name"), Some("Generated"), Some("first"));
        titles.merge(candidates(Some("New name"), None, Some("second")));
        assert_eq!(
            titles,
            candidates(Some("New name"), Some("Generated"), Some("first"))
        );

        let mut empty = TitleCandidates::default();
        empty.merge(candidates(None, Some("Generated"), Some("first")));
        assert_eq!(empty, candidates(None, Some("Generated"), Some("first")));
    }
}
