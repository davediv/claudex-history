//! Token usage: what a reply or a turn used, by token type and model (D-106).

use std::ops::AddAssign;

use serde::{Deserialize, Serialize};

/// Token counts by type.
///
/// The types are disjoint, except `reasoning`, which is the part of `output`
/// spent on reasoning. A source that counts cached input inside its input
/// total is normalised by its reader, so every source adds up the same way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TokenCounts {
    /// Input tokens neither read from nor written to the prompt cache.
    pub input: u64,
    /// Input tokens read from the prompt cache.
    pub cache_read: u64,
    /// Input tokens written to the prompt cache.
    pub cache_write: u64,
    /// Output tokens, reasoning included.
    pub output: u64,
    /// The part of `output` spent on reasoning, when the source records it.
    pub reasoning: u64,
}

impl TokenCounts {
    /// Every token counted once: input, cache reads, cache writes and output.
    /// Reasoning is part of output, so it is not added again.
    pub fn total(&self) -> u64 {
        self.input
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
            .saturating_add(self.output)
    }

    /// What these counts hold beyond `other`, type by type, none below zero.
    pub fn saturating_sub(self, other: Self) -> Self {
        Self {
            input: self.input.saturating_sub(other.input),
            cache_read: self.cache_read.saturating_sub(other.cache_read),
            cache_write: self.cache_write.saturating_sub(other.cache_write),
            output: self.output.saturating_sub(other.output),
            reasoning: self.reasoning.saturating_sub(other.reasoning),
        }
    }
}

impl AddAssign for TokenCounts {
    fn add_assign(&mut self, other: Self) {
        self.input = self.input.saturating_add(other.input);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
        self.output = self.output.saturating_add(other.output);
        self.reasoning = self.reasoning.saturating_add(other.reasoning);
    }
}

/// The tokens one reply or turn used, and the model they belong to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// The model, as the source names it; `None` when the source did not say.
    pub model: Option<String>,
    /// The tokens, by type.
    pub tokens: TokenCounts,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_counts_add_type_by_type() {
        let mut total = TokenCounts {
            input: 10,
            cache_read: 200,
            cache_write: 30,
            output: 40,
            reasoning: 5,
        };
        total += TokenCounts {
            input: 1,
            cache_read: 2,
            cache_write: 3,
            output: 4,
            reasoning: 1,
        };
        assert_eq!(
            total,
            TokenCounts {
                input: 11,
                cache_read: 202,
                cache_write: 33,
                output: 44,
                reasoning: 6,
            }
        );
    }

    #[test]
    fn token_counts_total_every_type_once_and_subtract_without_going_below_zero() {
        let counts = TokenCounts {
            input: 10,
            cache_read: 200,
            cache_write: 30,
            output: 40,
            reasoning: 5,
        };
        assert_eq!(counts.total(), 280, "reasoning is part of output");
        let less = counts.saturating_sub(TokenCounts {
            input: 4,
            cache_read: 300,
            cache_write: 30,
            output: 1,
            reasoning: 0,
        });
        assert_eq!(
            less,
            TokenCounts {
                input: 6,
                cache_read: 0,
                cache_write: 0,
                output: 39,
                reasoning: 5,
            }
        );
    }

    #[test]
    fn usage_serialises_tokens_by_type_with_its_model() {
        let usage = Usage {
            model: Some("model-a".into()),
            tokens: TokenCounts {
                input: 1,
                cache_read: 2,
                cache_write: 3,
                output: 4,
                reasoning: 0,
            },
        };
        let json = serde_json::to_value(&usage).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "model": "model-a",
                "tokens": { "input": 1, "cacheRead": 2, "cacheWrite": 3, "output": 4, "reasoning": 0 }
            })
        );
        assert_eq!(serde_json::from_value::<Usage>(json).unwrap(), usage);
    }
}
