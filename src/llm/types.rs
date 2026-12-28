use std::ops::AddAssign;

use anyhow::{Context, Result, bail};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

/// Describes one tool to the model.
#[derive(Debug, Clone)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    /// JSON Schema for the arguments.
    pub parameters: Value,
}

/// Everything the model sees in one call.
#[derive(Debug, Clone)]
pub struct Request {
    /// Tidy's own rules. Never put file contents here.
    pub instructions: String,
    /// The conversation so far.
    pub history: Vec<Value>,
    pub tools: Vec<ToolSpec>,
}

/// The model asking Tidy to run a tool.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub call_id: String,
    pub name: String,
    /// Written by the model, so it may not be what the tool expects.
    pub arguments: Value,
}

impl ToolCall {
    /// Parses the arguments strictly. Errors are worded for the model to read.
    pub fn parse<T: DeserializeOwned>(&self) -> Result<T> {
        T::deserialize(&self.arguments)
            .with_context(|| format!("invalid arguments for {}", self.name))
    }
}

/// Tokens used. Add these up to get the total for a run.
/// The three kinds of input have different prices, and don't overlap.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Usage {
    /// Input at the normal price.
    #[serde(rename = "input_tokens")]
    pub input: u64,
    /// Input read from the cache, which costs much less.
    #[serde(
        rename = "cache_read_input_tokens",
        default,
        deserialize_with = "or_zero"
    )]
    pub cache_read: u64,
    /// Input saved to the cache, which costs a little more.
    #[serde(
        rename = "cache_creation_input_tokens",
        default,
        deserialize_with = "or_zero"
    )]
    pub cache_write: u64,
    #[serde(rename = "output_tokens")]
    pub output: u64,
}

/// The API may send null instead of 0.
fn or_zero<'de, D: Deserializer<'de>>(value: D) -> Result<u64, D::Error> {
    Ok(Option::deserialize(value)?.unwrap_or(0))
}

impl Usage {
    pub fn total_input(&self) -> u64 {
        self.input + self.cache_read + self.cache_write
    }
}

impl AddAssign for Usage {
    fn add_assign(&mut self, other: Self) {
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.output += other.output;
    }
}

/// The model's answer.
#[derive(Debug, Clone, Default)]
pub struct Reply {
    /// The answer as history items. Add them unchanged before the next call.
    pub items: Vec<Value>,
    pub tool_calls: Vec<ToolCall>,
    pub text: String,
    pub usage: Usage,
}

/// The parts of a Claude API response that Tidy uses.
#[derive(Deserialize)]
struct RawResponse {
    content: Vec<Value>,
    stop_reason: String,
    #[serde(default)]
    stop_details: Value,
    usage: Usage,
}

impl Reply {
    /// Reads a response from the Claude Messages API.
    pub fn from_json(text: &str) -> Result<Self> {
        let raw: RawResponse =
            serde_json::from_str(text).context("the API sent a reply Tidy can't read")?;

        // Any other reason means the reply was cut off or refused. It may
        // contain half a tool call, so don't use it.
        match raw.stop_reason.as_str() {
            "tool_use" | "end_turn" => {}
            "max_tokens" => bail!("the model's reply was too long and was cut off"),
            "refusal" => bail!("the model refused to answer: {}", raw.stop_details),
            other => bail!("the model did not finish ({other})"),
        }

        // The API does not accept empty text in the history.
        let mut content = raw.content;
        content.retain(|block| block["type"] != "text" || block["text"] != "");

        let mut reply = Self {
            usage: raw.usage,
            ..Self::default()
        };
        for block in &content {
            match block["type"].as_str() {
                Some("tool_use") => reply.tool_calls.push(ToolCall {
                    call_id: text_field(block, "id")?,
                    name: text_field(block, "name")?,
                    arguments: block["input"].clone(),
                }),
                Some("text") => reply.text.push_str(&text_field(block, "text")?),
                _ => {} // For example "thinking". It stays in `items`.
            }
        }
        if !content.is_empty() {
            reply.items.push(assistant_message(content));
        }
        Ok(reply)
    }

    /// Makes a reply with one tool call, for the mock model.
    pub fn with_tool_call(call_id: &str, name: &str, arguments: Value) -> Self {
        Self {
            items: vec![assistant_message(vec![json!({
                "type": "tool_use",
                "id": call_id,
                "name": name,
                "input": arguments,
            })])],
            tool_calls: vec![ToolCall {
                call_id: call_id.into(),
                name: name.into(),
                arguments,
            }],
            ..Self::default()
        }
    }

    /// Makes a plain text reply, for the mock model.
    pub fn with_text(text: &str) -> Self {
        Self {
            items: vec![assistant_message(vec![
                json!({"type": "text", "text": text}),
            ])],
            text: text.into(),
            ..Self::default()
        }
    }
}

fn text_field(block: &Value, name: &str) -> Result<String> {
    let value = block[name].as_str();
    Ok(value
        .with_context(|| format!("part of the reply has no {name}"))?
        .to_string())
}

fn assistant_message(content: Vec<Value>) -> Value {
    json!({"role": "assistant", "content": content})
}

/// A history item holding text from Tidy or the user.
pub fn user_message(text: &str) -> Value {
    json!({"role": "user", "content": text})
}

/// A history item holding `(call_id, output)` for every tool call in a reply.
/// The API needs all of them together, right after the reply.
pub fn tool_results(results: &[(String, String)]) -> Value {
    let content: Vec<Value> = results
        .iter()
        .map(|(call_id, output)| {
            json!({"type": "tool_result", "tool_use_id": call_id, "content": output})
        })
        .collect();
    json!({"role": "user", "content": content})
}
