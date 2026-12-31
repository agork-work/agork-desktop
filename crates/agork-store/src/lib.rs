//! Persistência do agork em SQLite: agentes e workflows.
//!
//! Os tipos de domínio vêm de `agork_core`; este crate só sabe guardá-los e recuperá-los.
//! A validação (agente completo, workflow válido) continua no domínio, não no banco.

mod agents;
mod error;
mod messages;
mod runs;
mod schema;
mod secrets;
mod settings;
mod store;
mod vault;
mod workflows;

pub use error::{StoreError, StoreResult};
pub use messages::{ConversationRecord, MessageDiffContent, MessageDiffMeta, MessageRecord};
pub use runs::RunRecord;
pub use secrets::{delete_api_key, get_api_key, set_api_key, SecretError};
pub use store::Store;
pub use vault::{LocalVault, VaultError, VaultStatus};
