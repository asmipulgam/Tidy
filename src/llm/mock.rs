use std::collections::VecDeque;

use anyhow::{Context, Result};

use super::Model;
use super::types::{Reply, Request};

/// A pretend model that gives prepared replies. Free, and always the same.
#[derive(Default)]
pub struct MockModel {
    replies: VecDeque<Reply>,
    /// Every request it received, so tests can check them.
    pub requests: Vec<Request>,
}

impl MockModel {
    pub fn new(replies: impl IntoIterator<Item = Reply>) -> Self {
        Self {
            replies: replies.into_iter().collect(),
            requests: Vec::new(),
        }
    }
}

impl Model for MockModel {
    fn call(&mut self, request: &Request) -> Result<Reply> {
        self.requests.push(request.clone());
        self.replies
            .pop_front()
            .context("the mock model has no replies left")
    }
}
