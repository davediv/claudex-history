//! Masking likely secrets in what leaves the app (US-32, D-51, D-87): vendor
//! API keys, cloud and git tokens, JWTs, private-key blocks and `NAME=value`
//! secrets are replaced with a placeholder. It is best effort — no masking
//! can be complete, and the export dialog says so.
//!
//! Only a copy on its way out is masked: what the app keeps, the transcript
//! on screen and the archive are never changed here.
//!
//! The rules are data (`secrets.json`), shared with the mock backend so the
//! interface's own checks mask as the core does.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde::Deserialize;

/// The rules as written in `secrets.json`.
#[derive(Deserialize)]
struct RuleFile {
    placeholder: String,
    patterns: Vec<PatternRule>,
    assignment: AssignmentRule,
}

/// A secret recognised by its own shape, such as `ghp_…`.
#[derive(Deserialize)]
struct PatternRule {
    /// What it is, to name it when its pattern does not compile.
    name: String,
    pattern: String,
    /// The capture group that is the secret; 0, the default, is the match.
    #[serde(default)]
    group: usize,
}

/// A secret recognised by the name it is given: `NAME=value` or
/// `name: value`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssignmentRule {
    /// Captures the name, the separator, an opening quote and the value.
    pattern: String,
    /// Parts of a name that make it a secret's, such as `password`.
    words: Vec<String>,
    /// Two parts in a row that do, such as `api` `key`.
    pairs: Vec<[String; 2]>,
    /// A last part that makes it about a secret, not the secret itself, such
    /// as the `type` of `token_type`.
    descriptors: Vec<String>,
    /// Values that are never a secret, in lower case, such as `true`.
    ignored_values: Vec<String>,
    /// Characters a value that is never a secret starts with, such as the
    /// `$` of a variable.
    ignored_starts: String,
    /// The shortest value masked after `=`, or in quotes.
    min_length: usize,
    /// The shortest value masked after an unquoted `:`, which must also hold
    /// a digit: prose such as "Token: rotate it" is not a secret.
    min_loose_length: usize,
}

/// The rules, compiled once.
struct Rules {
    placeholder: String,
    patterns: Vec<(Regex, usize)>,
    assignment: Regex,
    names: AssignmentRule,
    /// What every secret's name holds, case aside: a secret word, the
    /// second of a secret pair, or `key`. A name holding none of them is
    /// told apart without splitting it into parts.
    hints: Vec<String>,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let file: RuleFile =
        serde_json::from_str(include_str!("secrets.json")).expect("secrets.json is valid");
    let compile = |name: &str, pattern: &str| {
        Regex::new(pattern).unwrap_or_else(|error| panic!("the {name} pattern: {error}"))
    };
    let names = file.assignment;
    let mut hints: Vec<String> = names.words.clone();
    hints.extend(names.pairs.iter().map(|[_, second]| second.clone()));
    hints.push("key".to_owned());
    hints.sort();
    hints.dedup();
    Rules {
        patterns: file
            .patterns
            .iter()
            .map(|rule| (compile(&rule.name, &rule.pattern), rule.group))
            .collect(),
        assignment: compile("assignment", &names.pattern),
        placeholder: file.placeholder,
        names,
        hints,
    }
});

/// What a masked secret is replaced with.
pub fn placeholder() -> &'static str {
    &RULES.placeholder
}

/// `text` with every likely secret replaced by the [`placeholder`]; borrowed
/// when it holds none.
pub fn mask(text: &str) -> Cow<'_, str> {
    let rules = &*RULES;
    let mut masked = Cow::Borrowed(text);
    for (regex, group) in &rules.patterns {
        if let Cow::Owned(changed) = regex.replace_all(&masked, |found: &Captures| {
            replace_group(found, *group, &rules.placeholder)
        }) {
            masked = Cow::Owned(changed);
        }
    }
    match assignments(&masked, rules) {
        Some(changed) => Cow::Owned(changed),
        None => masked,
    }
}

/// The match `found` with its capture `group` replaced by `placeholder`.
fn replace_group(found: &Captures, group: usize, placeholder: &str) -> String {
    let whole = found.get(0).expect("a match has a whole");
    let Some(secret) = found.get(group) else {
        return whole.as_str().to_owned();
    };
    let text = whole.as_str();
    let start = secret.start() - whole.start();
    let end = secret.end() - whole.start();
    format!("{}{placeholder}{}", &text[..start], &text[end..])
}

/// `text` with the values of the assignments that name a secret masked;
/// `None` when none does. An assignment that does not is looked into when
/// its value could hold one, so `cmd: DB_PASSWORD=…` is still found. Text is
/// copied only once a secret is found.
fn assignments(text: &str, rules: &Rules) -> Option<String> {
    let mut masked: Option<String> = None;
    // Where the text not yet copied to `masked` starts.
    let mut kept = 0;
    for found in rules.assignment.captures_iter(text) {
        let value = found.get(4).expect("the pattern captures a value");
        let name = found.get(1).map_or("", |name| name.as_str());
        let loose = found
            .get(2)
            .is_some_and(|separator| separator.as_str() == ":")
            && found.get(3).is_none_or(|quote| quote.as_str().is_empty());
        let replacement =
            if names_secret(name, rules) && holds_secret(value.as_str(), loose, &rules.names) {
                rules.placeholder.clone()
            } else if value.as_str().contains([':', '='])
                && let Some(inner) = assignments(value.as_str(), rules)
            {
                inner
            } else {
                continue;
            };
        let out = masked.get_or_insert_with(|| String::with_capacity(text.len()));
        out.push_str(&text[kept..value.start()]);
        out.push_str(&replacement);
        kept = value.end();
    }
    let mut out = masked?;
    out.push_str(&text[kept..]);
    Some(out)
}

/// Whether `name` is a secret's name: one of its parts is a secret word, or
/// two in a row a secret pair, or it is an environment variable ending in
/// `KEY` — unless its last part says it is only about one (`token_type`).
fn names_secret(name: &str, rules: &Rules) -> bool {
    if !rules
        .hints
        .iter()
        .any(|hint| contains_ignoring_case(name, hint))
    {
        return false;
    }
    let rules = &rules.names;
    let parts = parts(name);
    let Some(last) = parts.last() else {
        return false;
    };
    if rules
        .descriptors
        .iter()
        .any(|descriptor| descriptor == last)
    {
        return false;
    }
    let word = parts
        .iter()
        .any(|part| rules.words.iter().any(|word| word == part));
    let pair = parts.windows(2).any(|two| {
        rules
            .pairs
            .iter()
            .any(|[first, second]| two[0] == *first && two[1] == *second)
    });
    let environment_key =
        parts.len() > 1 && last == "key" && !name.chars().any(|c| c.is_ascii_lowercase());
    word || pair || environment_key
}

/// Whether `value` could be a secret rather than a setting, a variable or a
/// word: long enough, not only digits, not a variable or a known word.
fn holds_secret(value: &str, loose: bool, rules: &AssignmentRule) -> bool {
    let length = value.chars().count();
    length >= rules.min_length
        && !value.chars().all(|c| c.is_ascii_digit())
        && !value
            .chars()
            .next()
            .is_some_and(|first| rules.ignored_starts.contains(first))
        && !rules
            .ignored_values
            .iter()
            .any(|ignored| ignored.eq_ignore_ascii_case(value))
        && (!loose
            || (length >= rules.min_loose_length && value.chars().any(|c| c.is_ascii_digit())))
}

/// Whether `text` holds `part`, in lower case, ignoring the case of ASCII
/// letters.
fn contains_ignoring_case(text: &str, part: &str) -> bool {
    part.is_empty()
        || text
            .as_bytes()
            .windows(part.len())
            .any(|window| window.eq_ignore_ascii_case(part.as_bytes()))
}

/// The parts of a name, in lower case: split at anything but a letter or a
/// digit, and where a lower-case letter or digit meets an upper-case one
/// (`apiKey` is `api` `key`; `APIKEY` stays whole).
fn parts(name: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut after_lower = false;
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() {
            if !current.is_empty() {
                parts.push(std::mem::take(&mut current));
            }
            after_lower = false;
            continue;
        }
        if c.is_ascii_uppercase() && after_lower && !current.is_empty() {
            parts.push(std::mem::take(&mut current));
        }
        current.push(c.to_ascii_lowercase());
        after_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::expected;

    fn masked(text: &str) -> String {
        mask(text).into_owned()
    }

    /// Every fake secret planted in `cc-secrets`, by its format (D-87), with
    /// the text it is written in there: the AWS secret key has no shape of
    /// its own and is known by its name.
    fn planted() -> Vec<(String, String, String)> {
        expected()["secrets"]["planted"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(format, value)| {
                let secret = value.as_str().unwrap().to_owned();
                let written = match format.as_str() {
                    "awsSecret" => format!("AWS_SECRET_ACCESS_KEY={secret}"),
                    _ => secret.clone(),
                };
                (format.clone(), secret, written)
            })
            .collect()
    }

    /// The values in `cc-secrets` that look like secrets and are not.
    fn lookalikes() -> Vec<String> {
        let found = &expected()["secrets"]["lookalikes"];
        let mut values = vec![
            found["commit"].as_str().unwrap().to_owned(),
            found["uuid"].as_str().unwrap().to_owned(),
        ];
        values.extend(
            found["env"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_str().unwrap().to_owned()),
        );
        values
    }

    #[test]
    fn every_planted_fixture_secret_is_masked() {
        assert_eq!(planted().len(), 8);
        for (format, secret, written) in planted() {
            // As the session writes it, and inside a line of a config file.
            let alone = masked(&written);
            assert!(!alone.contains(&secret), "{format} is left: {alone}");
            assert!(alone.contains(placeholder()), "{format}: {alone}");
            let line = format!("config:\n  value = \"{written}\"\n");
            assert!(!masked(&line).contains(&secret), "{format} in a line");
        }
    }

    #[test]
    fn the_planted_aws_secret_is_masked_as_a_named_value() {
        let text = "AWS_SECRET_ACCESS_KEY=FAKE/fixture+AwsSecret0123456789ABCDEF01\n";
        assert_eq!(masked(text), "AWS_SECRET_ACCESS_KEY=[masked secret]\n");
    }

    #[test]
    fn look_alikes_are_left_as_they_are() {
        for value in lookalikes() {
            assert_eq!(masked(&value), value);
            let line = format!("release_commit = \"{value}\" and request_id: {value}");
            assert_eq!(masked(&line), line);
        }
        let ordinary = "NODE_ENV=production\nPORT=8080\nLOG_LEVEL=debug\nmax_tokens: 4096\n\
                        token_type: bearer\nsecret_name: harbor-tls\nPASSWORD_FILE=/run/pw\n\
                        Token: rotate it today\nsorted(items, key=lambda x: x[1])\n\
                        password: null\nAPI_KEY=$OPENAI_API_KEY\nif token == \"\": return\n";
        assert_eq!(masked(ordinary), ordinary);
        assert!(matches!(mask(ordinary), Cow::Borrowed(_)));
    }

    #[test]
    fn a_private_key_block_is_masked_whole_even_with_line_numbers_or_escapes() {
        let numbered = "    13\t-----BEGIN RSA PRIVATE KEY-----\n    14\tMIIEvQIBADANBg\n    \
                        15\t-----END RSA PRIVATE KEY-----\n    16\t\"\"\"";
        assert_eq!(masked(numbered), "    13\t[masked secret]\n    16\t\"\"\"");
        let escaped = r#"{"key": "-----BEGIN PRIVATE KEY-----\nMIIE\n-----END PRIVATE KEY-----"}"#;
        assert_eq!(masked(escaped), r#"{"key": "[masked secret]"}"#);
        let encrypted = "-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\n\
                         DEK-Info: AES-128-CBC,0A1B2C3D\n\nMIIE+/ab==\n\
                         -----END RSA PRIVATE KEY-----";
        assert_eq!(masked(encrypted), "[masked secret]");
        let quoted =
            "> ```\n> -----BEGIN PRIVATE KEY-----\n> MIIE\n> -----END PRIVATE KEY-----\n> ```";
        assert_eq!(masked(quoted), "> ```\n> [masked secret]\n> ```");
        let arrowed =
            "    13→-----BEGIN PRIVATE KEY-----\n    14→MIIE\n    15→-----END PRIVATE KEY-----";
        assert_eq!(masked(arrowed), "    13→[masked secret]");
    }

    #[test]
    fn a_key_block_never_reaches_across_a_heading_or_a_code_fence() {
        for text in [
            "Its first line is -----BEGIN PRIVATE KEY-----\n\n## Claude\n\nIts last is \
             -----END PRIVATE KEY-----",
            "```\n-----BEGIN PRIVATE KEY-----\n```\n\nand later -----END PRIVATE KEY-----",
            "**Output:** -----BEGIN PRIVATE KEY----- **then** -----END PRIVATE KEY-----",
        ] {
            assert_eq!(masked(text), text);
        }
    }

    #[test]
    fn named_secrets_are_masked_in_their_common_spellings() {
        for (text, expected) in [
            ("DB_PASSWORD=hunter22", "DB_PASSWORD=[masked secret]"),
            (
                "export STRIPE_KEY=abcd1234",
                "export STRIPE_KEY=[masked secret]",
            ),
            (
                r#""client_secret": "abc-def""#,
                r#""client_secret": "[masked secret]""#,
            ),
            ("password: hunter22", "password: [masked secret]"),
            ("apiKey = 'q8f3k2'", "apiKey = '[masked secret]'"),
            (
                "SECRET_KEY_BASE=f00dfeed",
                "SECRET_KEY_BASE=[masked secret]",
            ),
            ("x-api-key: 9a8b7c6d5e", "x-api-key: [masked secret]"),
            (
                "run: DB_PASSWORD=hunter22 make",
                "run: DB_PASSWORD=[masked secret] make",
            ),
        ] {
            assert_eq!(masked(text), expected, "{text}");
        }
    }

    #[test]
    fn other_known_formats_are_masked() {
        for secret in [
            "sk_live_0123456789abcdefABCD",
            "xoxb-0123456789-abcdefghij",
            "AIzaSyA0123456789abcdefghijklmnopqrstuv",
            "github_pat_0123456789abcdefghijkl_MNOP",
            "glpat-0123456789abcdefghij",
            "npm_0123456789abcdefghijklmnopqrstuvwxyz",
            "hf_0123456789abcdefghijklmnopqrstuvwx",
        ] {
            assert_eq!(masked(secret), "[masked secret]", "{secret}");
        }
        assert_eq!(
            masked("Authorization: Bearer abcdefghij0123456789xyz"),
            "Authorization: Bearer [masked secret]"
        );
        assert_eq!(
            masked("postgres://harbor:s3cretpass@db.example.com/app"),
            "postgres://harbor:[masked secret]@db.example.com/app"
        );
    }

    #[test]
    fn masking_twice_changes_nothing_more() {
        let text = "OPENAI_API_KEY=sk-proj-0123456789abcdefghijklmn\nDB_PASSWORD=hunter22";
        let once = masked(text);
        assert_eq!(masked(&once), once);
        assert_eq!(
            once,
            "OPENAI_API_KEY=[masked secret]\nDB_PASSWORD=[masked secret]"
        );
    }

    #[test]
    fn a_name_splits_into_its_parts() {
        assert_eq!(
            parts("AWS_SECRET_ACCESS_KEY"),
            ["aws", "secret", "access", "key"]
        );
        assert_eq!(parts("apiKey"), ["api", "key"]);
        assert_eq!(parts("APIKEY"), ["apikey"]);
        assert_eq!(parts("OAuth2Token"), ["oauth2", "token"]);
        assert_eq!(parts("x-api-key"), ["x", "api", "key"]);
    }
}
