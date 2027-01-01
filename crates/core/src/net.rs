//! Gemeinsame HTTP-Einstellungen für die wenigen Netzwerkzugriffe der App.

use std::time::Duration;

use ureq::Agent;

/// Zeitlimit für den ganzen Abruf, `None` für große Downloads.
pub fn agent(timeout: Option<Duration>) -> Agent {
    Agent::config_builder()
        .timeout_global(timeout)
        .timeout_connect(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .user_agent("chess-desktop-client/0.1")
        .build()
        .into()
}
