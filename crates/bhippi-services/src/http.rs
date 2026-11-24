use std::time::Duration;

use serde::de::DeserializeOwned;

use crate::error::ServiceError;

const USER_AGENT: &str = "BhippiOS/0.1";
const TIMEOUT: Duration = Duration::from_secs(8);

/// GET `url` with query parameters and return the response body as text.
pub(crate) fn get_text(url: &str, query: &[(&str, String)]) -> Result<String, ServiceError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .timeout_connect(Some(Duration::from_secs(4)))
        .user_agent(USER_AGENT)
        .build()
        .into();
    let mut req = agent.get(url);
    for (k, v) in query {
        req = req.query(k, v);
    }
    let mut resp = req.call().map_err(|e| ServiceError::Network(e.to_string()))?;
    resp.body_mut().read_to_string().map_err(|e| ServiceError::Network(e.to_string()))
}

pub(crate) fn parse_json<T: DeserializeOwned>(text: &str) -> Result<T, ServiceError> {
    serde_json::from_str(text).map_err(|e| ServiceError::Parse(e.to_string()))
}
