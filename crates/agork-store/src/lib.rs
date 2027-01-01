//! Persistência do agork em SQLite: agentes e workflows.
//!
//! Os tipos de domínio vêm de `agork_core`; este crate só sabe guardá-los e recuperá-los.
//! A validação (agente completo, workflow válido) continua no domínio, não no banco.

mod agents;
mod artifacts;
mod error;
mod messages;
mod quality;
mod runs;
mod schema;
mod secrets;
mod settings;
mod store;
mod vault;
mod workflows;

pub use artifacts::{ArtifactRecord, ArtifactScheduleRecord, ArtifactVersionRecord};
pub use error::{StoreError, StoreResult};
pub use messages::{ConversationRecord, MessageDiffContent, MessageDiffMeta, MessageRecord};
pub use quality::{
    QualityCheckRecord, QualityFixCycle, QualityFixFile, QualityGateRecord, QualityGateSummary,
    QualityReportStats,
};
pub use runs::RunRecord;
pub use secrets::{
    delete_api_key, desfazer_chaves_importadas, get_api_key, importar_chaves_ausentes, set_api_key,
    set_api_keys, SecretError,
};
pub use store::Store;
pub use vault::{abrir_backup, selar_backup, LocalVault, VaultError, VaultStatus};
