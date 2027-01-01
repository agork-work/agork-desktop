//! Cliente oficial do `agork-server` para o Agork Desktop (#114, #115, #116, #117).
//!
//! - `auth`: conexão de conta, login por código (device flow) e registro de dispositivo (#114).
//! - `skills_sync`: sincronização de manifesto de skills com backup local em conflitos (#115).
//! - `gateway`: configuração do gateway de modelos OpenAI-compatible (#116).
//! - `usage_queue`: fila offline de totais de uso por execução, sem prompts nem código (#117).

pub mod auth;
pub mod gateway;
pub mod skills_sync;
pub mod usage_queue;

pub use auth::{
    clear_cloud_token, load_cloud_token, poll_device_login, register_device, save_cloud_token,
    start_device_login, CloudAccountStatus, CloudAuthError, CloudDeviceCodeStart, CloudSession,
    CLOUD_TOKEN_SECRET_KEY,
};
pub use gateway::{gateway_endpoint, GatewayProviderConfig};
pub use skills_sync::{sync_cloud_skills, CloudSkillManifestItem, CloudSkillsSyncReport};
pub use usage_queue::{UsageAccumulator, UsageEventRecord, UsageQueue};
