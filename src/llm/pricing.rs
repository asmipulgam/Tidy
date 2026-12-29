use anyhow::{Result, bail};

use super::types::Usage;

/// Haiku 5.5 costs more when the whole prompt is longer than this.
const LONG_PROMPT: u64 = 100_000;

/// Prices in dollars per million tokens. Checked on 2026-12-28 at
/// https://platform.claude.com/docs/en/about-claude/pricing
#[derive(Debug, Clone, Copy)]
pub struct Price {
    input: f64,
    cache_read: f64,
    cache_write: f64,
    output: f64,
    /// Everything is multiplied by this for a long prompt.
    long_prompt: f64,
}

impl Price {
    /// Finds the price of a model. Without one, the cost limit can't work.
    pub fn of(model: &str) -> Result<Self> {
        let (input, cache_read, output, long_prompt) = match model {
            "claude-haiku-5-5" => (0.10, 0.01, 0.50, 5.0),
            "claude-sonnet-5-6" => (2.0, 0.10, 10.0, 1.0),
            "claude-opus-5-6" => (4.0, 0.20, 20.0, 1.0),
            _ => bail!(
                "Tidy doesn't know the price of {model:?}, so it can't limit the cost. \
                 Set LLM_MODEL to claude-haiku-5-5, claude-sonnet-5-6 or claude-opus-5-6"
            ),
        };
        Ok(Self {
            input,
            cache_read,
            cache_write: input * 1.25,
            output,
            long_prompt,
        })
    }

    /// The cost of one call, in dollars.
    pub fn cost(&self, usage: &Usage) -> f64 {
        let dollars = usage.input as f64 * self.input
            + usage.cache_read as f64 * self.cache_read
            + usage.cache_write as f64 * self.cache_write
            + usage.output as f64 * self.output;
        let factor = if usage.total_input() > LONG_PROMPT {
            self.long_prompt
        } else {
            1.0
        };
        dollars * factor / 1_000_000.0
    }
}
