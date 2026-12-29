use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};
use tidy::config::{ApiKey, Config, DEFAULT_MODEL, read_file};
use tidy::llm::Model;
use tidy::llm::client::AnthropicClient;
use tidy::llm::mock::MockModel;
use tidy::llm::types::{Reply, Request, Usage, tool_results, user_message};
use tidy::setup::save;
use tidy::tools::schemas::model_tools;

const KEY: &str = "test-secret-key";

fn config() -> Config {
    Config::from_lookup(|name| match name {
        "LLM_API_KEY" => Some(KEY.into()),
        _ => Some("test-model".into()),
    })
    .unwrap()
}

fn request() -> Request {
    Request {
        instructions: "rules".into(),
        history: vec![user_message("hello")],
        tools: model_tools(),
    }
}

/// Starts a fake API that gives these replies in order, then stops.
/// Returns its address, and the requests it received.
fn fake_api(replies: Vec<(u16, String)>) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let mut requests = Vec::new();
        for (status, body) in replies {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut request, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                request.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut content = vec![0; length];
            reader.read_exact(&mut content).unwrap();
            request.push_str(&String::from_utf8(content).unwrap());
            requests.push(request);
            write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
        requests
    });
    (url, server)
}

fn call(url: &str) -> anyhow::Result<Reply> {
    AnthropicClient::with_url(config(), url, Duration::from_millis(1)).call(&request())
}

fn good_reply() -> String {
    json!({
        "type": "message",
        "role": "assistant",
        "content": [
            {"type": "thinking", "thinking": "", "signature": "abc"},
            {"type": "text", "text": ""},
            {"type": "tool_use", "id": "call_1", "name": "hash_file", "input": {"path": "a.txt"}},
        ],
        "stop_reason": "tool_use",
        "stop_details": null,
        "usage": {
            "input_tokens": 60,
            "cache_read_input_tokens": 40,
            "cache_creation_input_tokens": 10,
            "output_tokens": 20,
        },
    })
    .to_string()
}

fn error_reply(kind: &str, code: Option<&str>, message: &str) -> String {
    let details = json!({"error_code": code});
    json!({"type": "error", "error": {"type": kind, "message": message, "details": details}})
        .to_string()
}

#[test]
fn reads_a_tool_call_and_usage() {
    let (url, _server) = fake_api(vec![(200, good_reply())]);
    let reply = call(&url).unwrap();

    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].name, "hash_file");
    let arguments: Value = reply.tool_calls[0].parse().unwrap();
    assert_eq!(arguments["path"], "a.txt");

    // Thinking must stay in the history unchanged. Empty text must not.
    let content = &reply.items[0]["content"];
    assert_eq!(content.as_array().unwrap().len(), 2);
    assert_eq!(content[0]["signature"], "abc");

    let expected = Usage {
        input: 60,
        cache_read: 40,
        cache_write: 10,
        output: 20,
    };
    assert_eq!(reply.usage, expected);
    assert_eq!(reply.usage.total_input(), 110);
}

#[test]
fn sends_the_request_in_the_form_claude_expects() {
    let (url, server) = fake_api(vec![(200, good_reply())]);
    call(&url).unwrap();

    let sent = server.join().unwrap().remove(0);
    let (headers, body) = sent.split_once("\r\n\r\n").unwrap();
    let headers = headers.to_lowercase();
    assert!(headers.contains(&format!("x-api-key: {KEY}")));
    assert!(headers.contains("anthropic-version: 2026-10-21"));

    let body: Value = serde_json::from_str(body).unwrap();
    assert_eq!(body["model"], "test-model");
    assert_eq!(body["system"], "rules");
    assert_eq!(body["messages"][0]["content"], "hello");
    assert_eq!(body["tools"].as_array().unwrap().len(), 4);
    for tool in body["tools"].as_array().unwrap() {
        assert_eq!(tool["strict"], true);
        assert_eq!(tool["input_schema"]["additionalProperties"], false);
    }
}

#[test]
fn all_tool_results_go_in_one_message() {
    let results = [("a".into(), "one".into()), ("b".into(), "two".into())];
    let message = tool_results(&results);
    assert_eq!(message["role"], "user");
    assert_eq!(message["content"][0]["tool_use_id"], "a");
    assert_eq!(message["content"][1]["content"], "two");
}

#[test]
fn retries_after_a_temporary_error() {
    let busy = error_reply("overloaded_error", None, "busy");
    let (url, server) = fake_api(vec![(529, busy), (200, good_reply())]);
    assert!(call(&url).is_ok());
    assert_eq!(server.join().unwrap().len(), 2);
}

#[test]
fn stops_after_three_retries() {
    let slow = (429, error_reply("rate_limit_error", None, "slow down"));
    let (url, server) = fake_api(vec![slow; 4]);
    let error = format!("{:#}", call(&url).unwrap_err());
    assert!(error.contains("gave up after 3 retries"), "{error}");
    assert_eq!(server.join().unwrap().len(), 4);
}

#[test]
fn does_not_retry_when_out_of_credit() {
    let spend_cap = Some("enforced_spend_limit_reached");
    for reply in [
        (402, error_reply("billing_error", None, "x")),
        (429, error_reply("rate_limit_error", spend_cap, "x")),
    ] {
        let (url, _server) = fake_api(vec![reply]);
        let error = format!("{:#}", call(&url).unwrap_err());
        assert!(error.contains("no credit left"), "{error}");
    }
}

#[test]
fn a_wrong_model_name_is_a_clear_error() {
    let (url, _server) = fake_api(vec![(404, error_reply("not_found_error", None, "x"))]);
    let error = format!("{:#}", call(&url).unwrap_err());
    assert!(error.contains("LLM_MODEL"), "{error}");
}

#[test]
fn the_key_never_appears_in_errors_or_logs() {
    let message = format!("Incorrect API key provided: {KEY}");
    let (url, _server) = fake_api(vec![(
        401,
        error_reply("authentication_error", None, &message),
    )]);
    let error = format!("{:?}", call(&url).unwrap_err());
    assert!(error.contains("LLM_API_KEY"), "{error}");
    assert!(!error.contains(KEY));
    assert!(!format!("{:?}", config()).contains(KEY));
}

#[test]
fn damaged_or_unfinished_replies_are_errors() {
    let reply = |stop_reason: &str, content: Value| {
        json!({
            "content": content,
            "stop_reason": stop_reason,
            "usage": {"input_tokens": 1, "output_tokens": 1, "cache_read_input_tokens": null},
        })
        .to_string()
    };
    let call = json!([{"type": "tool_use", "id": "1", "name": "hash_file", "input": {}}]);
    let no_name = json!([{"type": "tool_use", "id": "1", "input": {}}]);

    assert!(Reply::from_json(&reply("tool_use", call.clone())).is_ok());
    for bad in [
        String::new(),
        "not json".into(),
        "{}".into(),
        reply("max_tokens", call.clone()),
        reply("refusal", call.clone()),
        reply("schema_enforcement_failed", call),
        reply("tool_use", no_name),
    ] {
        assert!(Reply::from_json(&bad).is_err(), "accepted {bad:?}");
    }
}

#[test]
fn missing_or_empty_settings_are_clear_errors() {
    for value in [None, Some(" ".to_string())] {
        let error = Config::from_lookup(|_| value.clone()).unwrap_err();
        assert!(error.to_string().contains("LLM_API_KEY is missing"));
    }
}

#[test]
fn the_model_gets_four_tools_and_never_apply_plan() {
    let names: Vec<_> = model_tools().iter().map(|tool| tool.name).collect();
    assert_eq!(
        names,
        ["list_dir", "read_snippet", "hash_file", "propose_move"]
    );
}

#[test]
fn mock_model_gives_prepared_replies() {
    let mut model = MockModel::new([
        Reply::with_tool_call("1", "hash_file", json!({"path": "a.txt"})),
        Reply::with_text("done"),
    ]);
    assert_eq!(
        model.call(&request()).unwrap().tool_calls[0].name,
        "hash_file"
    );
    assert_eq!(model.call(&request()).unwrap().text, "done");
    assert!(model.call(&request()).is_err());
    assert_eq!(model.requests.len(), 3);
}

#[test]
fn setup_checks_the_key_without_showing_it() {
    let check = |status, body| {
        let (url, server) = fake_api(vec![(status, body)]);
        let result = AnthropicClient::with_url(config(), &url, Duration::from_millis(1)).check();
        (result, server.join().unwrap().remove(0))
    };
    let (result, sent) = check(200, "{}".into());
    assert!(result.is_ok());
    assert!(sent.starts_with("GET /models/test-model "), "{sent}");

    let message = format!("bad key {KEY}");
    let (result, _) = check(401, error_reply("authentication_error", None, &message));
    let error = format!("{:?}", result.unwrap_err());
    assert!(
        error.contains("rejected") && !error.contains(KEY),
        "{error}"
    );
}

#[test]
fn saved_settings_can_be_read_back_and_are_private() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("new/folder/.env");
    save(&config(), &path).unwrap();
    save(&config(), &path).unwrap(); // Replacing also works.

    let saved = read_file(&path).unwrap();
    let loaded = Config::from_lookup(|name| saved.get(name).cloned()).unwrap();
    assert_eq!(loaded.api_key.expose(), KEY);
    assert_eq!(loaded.model, "test-model");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn bad_keys_are_refused_and_the_model_is_optional() {
    for bad in ["two words", "key\nLLM_MODEL=x", "k\u{e9}y", "a=b", ""] {
        assert!(ApiKey::new(bad).is_err(), "accepted {bad:?}");
    }
    let only_key = Config::from_lookup(|name| (name == "LLM_API_KEY").then(|| KEY.into()));
    assert_eq!(only_key.unwrap().model, DEFAULT_MODEL);
}
