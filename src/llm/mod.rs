pub mod client;
pub mod mock;
pub mod pricing;
pub mod types;

use anyhow::Result;

use types::{Reply, Request};

/// Anything that can answer a request: the real API, or a mock in tests.
pub trait Model {
    fn call(&mut self, request: &Request) -> Result<Reply>;
}
