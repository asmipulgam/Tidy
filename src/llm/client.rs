use std::thread::sleep;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use ureq::Agent;
use ureq::http::HeaderMap;

use super::Model;
use super::types::{Reply, Request};
use crate::config::Config;

const API_URL: &str = "https://api.anthropic.com/v1";
const API_VERSION: &str = "2026-10-21";
const MAX_RETRIES: u32 = 3;
const MAX_WAIT: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(300);
/// Limits the reply length, and so the cost. Includes the model's thinking.
const MAX_OUTPUT_TOKENS: u32 = 32_000;
/// How hard the model thinks: low, medium, high, xhigh or max.
const EFFORT: &str = "medium";

/// Talks to the Claude API. This is the only file that uses the internet.
pub struct AnthropicClient {
    agent: Agent,
    config: Config,
    url: String,
    first_wait: Duration,
}

/// Why one attempt failed, and whether to try again.
enum Failure {
    Retry {
        error: anyhow::Error,
        wait: Option<Duration>,
    },
    Stop(anyhow::Error),
}

impl AnthropicClient {
    pub fn new(config: Config) -> Self {
        Self::with_url(config, API_URL, Duration::from_secs(1))
    }

    /// Uses another address and wait time, so tests can use a fake server.
    pub fn with_url(config: Config, url: &str, first_wait: Duration) -> Self {
        let agent = Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        Self {
            agent,
            config,
            url: url.to_string(),
            first_wait,
        }
    }

    fn send(&self, body: &Value) -> Result<Reply, Failure> {
        let response = self
            .agent
            .post(format!("{}/messages", self.url))
            .header("x-api-key", self.config.api_key.expose())
            .header("anthropic-version", API_VERSION)
            .header("Content-Type", "application/json")
            .send(body.to_string());

        let retry = |error| Failure::Retry { error, wait: None };
        let mut response =
            response.map_err(|err| retry(anyhow!("could not reach the API: {err}")))?;
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|err| retry(anyhow!("the API reply was cut off: {err}")))?;

        let status = response.status().as_u16();
        if status == 200 {
            return Reply::from_json(&text).map_err(Failure::Stop);
        }
        Err(self.explain(status, &text, response.headers()))
    }

    /// Checks that the key works and may use the model. Costs nothing.
    pub fn check(&self) -> Result<()> {
        let mut response = self
            .agent
            .get(format!("{}/models/{}", self.url, self.config.model))
            .header("x-api-key", self.config.api_key.expose())
            .header("anthropic-version", API_VERSION)
            .call()
            .map_err(|err| anyhow!("could not reach the API: {err}"))?;
        let status = response.status().as_u16();
        if status == 200 {
            return Ok(());
        }
        let text = response.body_mut().read_to_string().unwrap_or_default();
        match self.explain(status, &text, response.headers()) {
            Failure::Stop(error) | Failure::Retry { error, .. } => Err(error),
        }
    }

    /// Turns an error response into a clear message.
    fn explain(&self, status: u16, text: &str, headers: &HeaderMap) -> Failure {
        let body: Value = serde_json::from_str(text).unwrap_or_default();
        let error = &body["error"];
        let code = &error["details"]["error_code"];

        if status == 401 {
            // Don't show the API's own message, in case it repeats the key.
            return Failure::Stop(anyhow!(
                "the API key was rejected. Run `tidy setup`, or check LLM_API_KEY"
            ));
        }
        if status == 402 || code == "enforced_spend_limit_reached" {
            return Failure::Stop(anyhow!(
                "your Claude API account has no credit left or hit a spending limit. \
                 Check the Billing page on platform.claude.com"
            ));
        }
        if status == 404 {
            return Failure::Stop(anyhow!(
                "the model {:?} was not found. Check LLM_MODEL",
                self.config.model
            ));
        }

        let message = error["message"].as_str().unwrap_or("no details given");
        let error = anyhow!("the API returned error {status}: {message}");
        if status == 429 || status >= 500 {
            Failure::Retry {
                error,
                wait: retry_after(headers),
            }
        } else {
            Failure::Stop(error)
        }
    }
}

impl Model for AnthropicClient {
    fn call(&mut self, request: &Request) -> Result<Reply> {
        let body = request_body(&self.config.model, request);
        let mut wait = self.first_wait;

        for attempt in 0..=MAX_RETRIES {
            match self.send(&body) {
                Ok(reply) => return Ok(reply),
                Err(Failure::Stop(error)) => return Err(error),
                Err(Failure::Retry { error, .. }) if attempt == MAX_RETRIES => {
                    return Err(error.context(format!("gave up after {MAX_RETRIES} retries")));
                }
                Err(Failure::Retry { error, wait: asked }) => {
                    // Wait as long as the API asks, or double the wait each time.
                    let pause = asked.unwrap_or(wait).min(MAX_WAIT);
                    eprintln!("{error}. Trying again in {:.0?}...", pause);
                    sleep(pause);
                    wait *= 2;
                }
            }
        }
        bail!("no attempts were made")
    }
}

fn request_body(model: &str, request: &Request) -> Value {
    let tools: Vec<Value> = request
        .tools
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "input_schema": tool.parameters,
                "strict": true,
            })
        })
        .collect();

    json!({
        "model": model,
        "max_tokens": MAX_OUTPUT_TOKENS,
        "system": request.instructions,
        "messages": request.history,
        "tools": tools,
        "output_config": {"effort": EFFORT},
        // Repeated parts of the conversation are cached, which costs less.
        "cache_control": {"type": "ephemeral"},
    })
}

fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let seconds = headers.get("retry-after")?.to_str().ok()?.parse().ok()?;
    Some(Duration::from_secs(seconds))
}
