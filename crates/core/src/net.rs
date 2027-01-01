//! Shared HTTP settings for the app's few network requests.

use std::time::Duration;

use ureq::Agent;

/// Time limit for the whole request, `None` for large downloads.
pub fn agent(timeout: Option<Duration>) -> Agent {
    Agent::config_builder()
        .timeout_global(timeout)
        .timeout_connect(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .user_agent("chess-desktop-client/0.1")
        .build()
        .into()
}
