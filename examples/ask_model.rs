//! Sends one real request to Claude and prints the tool calls that come back.
//! It uses made-up file names, so nothing from your computer is sent.
//! Run with: cargo run --example ask_model

use anyhow::Result;
use tidy::config::Config;
use tidy::llm::Model;
use tidy::llm::client::AnthropicClient;
use tidy::llm::types::{Request, user_message};
use tidy::plan::safe_text;
use tidy::tools::schemas::model_tools;

fn main() -> Result<()> {
    let config = Config::load()?;
    println!("Asking {}...", config.model);

    let request = Request {
        instructions: "You organize messy folders. Use the tools to propose moves.".into(),
        history: vec![user_message(
            "The folder has: target_invoice_nov_2026.pdf, resume_final.docx, \
             Screenshot 2026-11-03.png. Propose a place for each file.",
        )],
        tools: model_tools(),
    };
    let reply = AnthropicClient::new(config).call(&request)?;

    for call in &reply.tool_calls {
        println!(
            "Tool call: {} {}",
            call.name,
            safe_text(&call.arguments.to_string())
        );
    }
    if !reply.text.is_empty() {
        println!("Text: {}", safe_text(&reply.text));
    }
    println!(
        "Tokens: {} in, {} out",
        reply.usage.total_input(),
        reply.usage.output
    );
    Ok(())
}
