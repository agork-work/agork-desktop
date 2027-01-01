//! Configuração do gateway de modelos do `agork-server` como provedor OpenAI-compatible (#116).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProviderConfig {
    pub provider_id: String,
    pub base_url: String,
    pub supports_streaming: bool,
    pub supports_tools: bool,
}

/// Constrói a configuração do endpoint OpenAI-compatible do gateway do `agork-server`.
pub fn gateway_endpoint(server_url: &str) -> GatewayProviderConfig {
    let base = server_url.trim().trim_end_matches('/');
    GatewayProviderConfig {
        provider_id: "agork-cloud".to_string(),
        base_url: format!("{base}/v1"),
        supports_streaming: true,
        supports_tools: true,
    }
}
