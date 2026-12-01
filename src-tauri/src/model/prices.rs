//! The price table bundled with each release (§5.1 Price entry, D-41): what
//! a model's tokens cost through its vendor's API, by token type, so stats
//! can show an API-equivalent estimate. Prices cannot be edited; a model the
//! table does not price shows tokens only.
//!
//! `prices.json` holds one entry per model: its id as the vendor's API names
//! it, any alias that resolves to it, the price of each token type in US
//! dollars per million tokens, and the day the price was read from the
//! vendor's page, with that page. Each price was read from the page when the
//! table was made, never written from memory; updating it means reading the
//! pages again and changing the entry's date.
//!
//! Prices are the standard tier's, for requests of ordinary length: not
//! batch, fast mode, long context or a regional endpoint. A cache write is
//! priced at the rate of the shorter cache duration (Anthropic's 5-minute,
//! OpenAI's 30-minute), as the sources record no split by duration; an
//! OpenAI model whose page lists no write price is charged nothing for one.
//! A model priced in tiers by prompt length (Claude Haiku 5.5) is left out,
//! as usage is added up before it is priced.
//!
//! A model id matches an entry when it is the entry's model or one of its
//! aliases, as is or once a snapshot date is taken off its end: `-YYYYMMDD`
//! as Anthropic dates models before the 4.6 generation
//! (`claude-opus-4-5-20251101` is `claude-opus-4-5`), or `-YYYY-MM-DD` as
//! OpenAI dates its snapshots (`o4-mini-2025-04-16` is `o4-mini`).

use std::sync::OnceLock;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::TokenCounts;

/// One model's price, by token type (§5.1 Price entry).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PriceEntry {
    /// The model, as its vendor's API names it.
    pub model: String,
    /// Other ids that resolve to the same model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// US dollars per million input tokens neither read from nor written to
    /// the prompt cache.
    pub input: f64,
    /// US dollars per million input tokens read from the prompt cache.
    pub cache_read: f64,
    /// US dollars per million input tokens written to the prompt cache.
    pub cache_write: f64,
    /// US dollars per million output tokens, reasoning included.
    pub output: f64,
    /// The day the prices were read from `source`.
    pub date: NaiveDate,
    /// The vendor's page the prices were read from.
    pub source: String,
}

impl PriceEntry {
    /// What `tokens` cost at these prices, in US dollars. Reasoning is part
    /// of output, so it is not priced again.
    pub fn cost(&self, tokens: &TokenCounts) -> f64 {
        let priced = |count: u64, per_million: f64| count as f64 * per_million;
        (priced(tokens.input, self.input)
            + priced(tokens.cache_read, self.cache_read)
            + priced(tokens.cache_write, self.cache_write)
            + priced(tokens.output, self.output))
            / 1_000_000.0
    }

    /// Whether `model` names this entry's model, or one of its aliases.
    fn names(&self, model: &str) -> bool {
        self.model == model || self.aliases.iter().any(|alias| alias == model)
    }
}

/// The bundled price table.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PriceTable {
    /// What the prices are in.
    unit: String,
    /// One entry per model.
    entries: Vec<PriceEntry>,
}

impl PriceTable {
    /// The table bundled with this release (`prices.json`). A test checks
    /// that it reads.
    pub fn bundled() -> &'static Self {
        static TABLE: OnceLock<PriceTable> = OnceLock::new();
        TABLE.get_or_init(|| {
            serde_json::from_str(include_str!("prices.json"))
                .expect("the bundled price table reads, as a test checks")
        })
    }

    /// What the prices are in: US dollars per million tokens.
    pub fn unit(&self) -> &str {
        &self.unit
    }

    /// Every entry, in the table's order.
    pub fn entries(&self) -> &[PriceEntry] {
        &self.entries
    }

    /// The price of `model`, if the table has one: matched as is, or once a
    /// snapshot date is taken off its end.
    pub fn find(&self, model: &str) -> Option<&PriceEntry> {
        let undated = without_date(model);
        [Some(model), undated]
            .into_iter()
            .flatten()
            .find_map(|id| self.entries.iter().find(|entry| entry.names(id)))
    }

    /// What `tokens` of `model` cost, in US dollars; `None` when the model is
    /// not named or the table has no price for it (D-41).
    pub fn cost(&self, model: Option<&str>, tokens: &TokenCounts) -> Option<f64> {
        model
            .and_then(|model| self.find(model))
            .map(|entry| entry.cost(tokens))
    }
}

/// `model` without the snapshot date on its end, `-YYYYMMDD` or
/// `-YYYY-MM-DD`; `None` when it ends in neither.
fn without_date(model: &str) -> Option<&str> {
    let digits =
        |text: &str, count: usize| text.len() == count && text.bytes().all(|b| b.is_ascii_digit());
    let (rest, last) = model.rsplit_once('-')?;
    if digits(last, 8) {
        return Some(rest);
    }
    let (rest, month) = rest.rsplit_once('-')?;
    let (rest, year) = rest.rsplit_once('-')?;
    (digits(year, 4) && digits(month, 2) && digits(last, 2)).then_some(rest)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::test_support::expected;

    /// The vendors' pricing pages each price may come from.
    const VENDOR_PAGES: [&str; 2] = [
        "https://platform.claude.com/docs/en/",
        "https://developers.openai.com/api/docs/",
    ];

    /// The reply models in the author's own stores when the table was made
    /// (2026-12-01), which the table must price.
    const AUTHOR_MODELS: [&str; 16] = [
        "claude-opus-5-5",
        "claude-sonnet-5-5",
        "claude-fable-5-2",
        "gpt-5.3-codex",
        "gpt-6.1-sol",
        "gpt-5.6-sol",
        "gpt-5-codex",
        "gpt-5.1-codex-max",
        "gpt-5.1-codex",
        "gpt-6-astra",
        "gpt-5.4",
        "gpt-5.2-codex",
        "gpt-5.5",
        "gpt-6-sol",
        "gpt-5.2",
        "o4-mini",
    ];

    /// A model in the author's stores that no vendor page prices: OpenAI
    /// lists no price for it, so it shows tokens only.
    const AUTHOR_UNPRICED: &str = "codex-auto-review";

    #[test]
    fn every_price_entry_has_a_model_non_negative_prices_a_date_and_a_source() {
        let table = PriceTable::bundled();
        assert_eq!(table.unit(), "USD per million tokens");
        assert!(!table.entries().is_empty());
        let mut ids = HashSet::new();
        for entry in table.entries() {
            let model = &entry.model;
            assert!(!model.trim().is_empty(), "an entry has no model");
            for id in std::iter::once(model).chain(&entry.aliases) {
                assert!(ids.insert(id.clone()), "{id} is priced twice");
                assert_eq!(without_date(id), None, "{id} should be named undated");
            }
            for (kind, price) in [
                ("input", entry.input),
                ("cache read", entry.cache_read),
                ("cache write", entry.cache_write),
                ("output", entry.output),
            ] {
                assert!(
                    price.is_finite() && price >= 0.0,
                    "{model}: {kind} price {price}"
                );
            }
            assert!(entry.input > 0.0 && entry.output > 0.0, "{model} is free");
            assert!(
                entry.date >= NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                "{model}: dated {}",
                entry.date
            );
            assert!(
                VENDOR_PAGES
                    .iter()
                    .any(|page| entry.source.starts_with(page)),
                "{model}: {} is not a vendor's page",
                entry.source
            );
        }
    }

    #[test]
    fn the_table_prices_every_fixture_model_meant_to_be_priced_and_none_other() {
        let figures = expected();
        let unpriced: Vec<&str> = figures["unpricedModels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|model| model.as_str().unwrap())
            .collect();
        assert_eq!(unpriced, ["fixture-unpriced-model"]);
        let table = PriceTable::bundled();
        for model in figures["tokensByModel"].as_object().unwrap().keys() {
            assert_eq!(
                table.find(model).is_some(),
                !unpriced.contains(&model.as_str()),
                "{model}"
            );
        }
    }

    #[test]
    fn the_table_prices_every_model_in_the_authors_stores_a_vendor_prices() {
        let table = PriceTable::bundled();
        for model in AUTHOR_MODELS {
            assert!(table.find(model).is_some(), "{model} has no price");
        }
        assert!(table.find(AUTHOR_UNPRICED).is_none());
    }

    #[test]
    fn a_dated_model_id_has_its_undated_models_price() {
        let table = PriceTable::bundled();
        for (dated, undated) in [
            ("claude-opus-4-5-20251101", "claude-opus-4-5"),
            ("claude-sonnet-4-5-20250929", "claude-sonnet-4-5"),
            ("claude-haiku-4-5-20251001", "claude-haiku-4-5"),
            ("claude-opus-4-20250514", "claude-opus-4"),
            ("o4-mini-2025-04-16", "o4-mini"),
        ] {
            assert_eq!(
                table.find(dated).map(|entry| entry.model.as_str()),
                Some(undated),
                "{dated}"
            );
        }
        assert_eq!(
            table.find("gpt-5.6").map(|entry| entry.model.as_str()),
            Some("gpt-5.6-sol"),
            "an alias"
        );
        for unknown in [
            "claude-opus-4-5-preview",
            "claude-opus-4-5-2025110",
            "gpt-5.1-codex-2025-1-01",
            "fixture-unpriced-model",
            "<synthetic>",
            "",
        ] {
            assert!(table.find(unknown).is_none(), "{unknown}");
        }
    }

    #[test]
    fn a_cost_prices_each_token_type_per_million_and_reasoning_not_again() {
        let table = PriceTable::bundled();
        let tokens = TokenCounts {
            input: 1_000_000,
            cache_read: 2_000_000,
            cache_write: 1_000_000,
            output: 1_000_000,
            reasoning: 500_000,
        };
        // Claude Opus 4.5: $5 input, $0.50 cache read, $6.25 cache write,
        // $25 output per million tokens.
        let cost = table
            .cost(Some("claude-opus-4-5-20251101"), &tokens)
            .unwrap();
        assert!((cost - 37.25).abs() < 1e-9, "{cost}");
        assert_eq!(table.cost(Some("fixture-unpriced-model"), &tokens), None);
        assert_eq!(table.cost(None, &tokens), None);
        assert_eq!(
            table.cost(Some("gpt-5.3-codex"), &TokenCounts::default()),
            Some(0.0)
        );
    }
}
