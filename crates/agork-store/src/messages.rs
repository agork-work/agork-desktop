//! Persistência incremental de conversas, mensagens paginadas e diffs deduplicados por hash.

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{Store, StoreResult};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationRecord {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub project_root: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRecord {
    pub id: String,
    pub conversation_id: String,
    pub seq: i64,
    pub role: String,
    pub payload: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageDiffMeta {
    pub message_id: String,
    pub file_path: String,
    pub added_lines: i64,
    pub removed_lines: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageDiffContent {
    pub message_id: String,
    pub file_path: String,
    pub added_lines: i64,
    pub removed_lines: i64,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Hash determinístico de 128 bits (dois FNV-1a 64-bit com seeds distintas) para deduplicar blobs.
fn content_hash(text: &str) -> String {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    for b in text.as_bytes() {
        h1 ^= u64::from(*b);
        h1 = h1.wrapping_mul(0x100000001b3);
        h2 = h2.wrapping_mul(0x100000001b3);
        h2 ^= u64::from(*b);
    }
    format!("{h1:016x}{h2:016x}")
}

fn count_diff_lines(before: Option<&str>, after: Option<&str>) -> (i64, i64) {
    let b_lines: Vec<&str> = before.map(|s| s.lines().collect()).unwrap_or_default();
    let a_lines: Vec<&str> = after.map(|s| s.lines().collect()).unwrap_or_default();
    let mut added = 0i64;
    let mut removed = 0i64;
    let max_len = b_lines.len().max(a_lines.len());
    for i in 0..max_len {
        match (b_lines.get(i), a_lines.get(i)) {
            (Some(b), Some(a)) if b != a => {
                removed += 1;
                added += 1;
            }
            (Some(_), None) => removed += 1,
            (None, Some(_)) => added += 1,
            _ => {}
        }
    }
    (added, removed)
}

impl Store {
    pub fn upsert_conversation(&self, conv: &ConversationRecord) -> StoreResult<()> {
        self.conexao().execute(
            "INSERT INTO conversations (id, kind, title, project_root, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
               kind = excluded.kind,
               title = excluded.title,
               project_root = excluded.project_root,
               updated_at = excluded.updated_at",
            params![
                conv.id,
                conv.kind,
                conv.title,
                conv.project_root,
                conv.updated_at
            ],
        )?;
        Ok(())
    }

    pub fn list_conversations(&self, kind: Option<&str>) -> StoreResult<Vec<ConversationRecord>> {
        let mut out = Vec::new();
        if let Some(k) = kind {
            let mut stmt = self.conexao().prepare(
                "SELECT id, kind, title, project_root, updated_at
                 FROM conversations WHERE kind = ?1 ORDER BY updated_at DESC",
            )?;
            let rows = stmt.query_map(params![k], |row| {
                Ok(ConversationRecord {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    title: row.get(2)?,
                    project_root: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = self.conexao().prepare(
                "SELECT id, kind, title, project_root, updated_at
                 FROM conversations ORDER BY updated_at DESC",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(ConversationRecord {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    title: row.get(2)?,
                    project_root: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    /// Grava ou atualiza uma única mensagem sem regravar o restante do histórico.
    pub fn upsert_message(&self, msg: &MessageRecord) -> StoreResult<()> {
        self.conexao().execute(
            "INSERT INTO messages (id, conversation_id, seq, role, payload, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
               seq = excluded.seq,
               role = excluded.role,
               payload = excluded.payload",
            params![
                msg.id,
                msg.conversation_id,
                msg.seq,
                msg.role,
                msg.payload,
                msg.created_at
            ],
        )?;
        Ok(())
    }

    /// Carrega uma página de mensagens em ordem crescente de `seq`.
    pub fn list_messages_page(
        &self,
        conversation_id: &str,
        before_seq: Option<i64>,
        limit: usize,
    ) -> StoreResult<Vec<MessageRecord>> {
        let limit_i64 = i64::try_from(limit.clamp(1, 500)).unwrap_or(50);
        let mut out = Vec::new();
        if let Some(cursor) = before_seq {
            let mut stmt = self.conexao().prepare(
                "SELECT id, conversation_id, seq, role, payload, created_at
                 FROM messages
                 WHERE conversation_id = ?1 AND seq < ?2
                 ORDER BY seq DESC
                 LIMIT ?3",
            )?;
            let rows = stmt.query_map(params![conversation_id, cursor, limit_i64], |row| {
                Ok(MessageRecord {
                    id: row.get(0)?,
                    conversation_id: row.get(1)?,
                    seq: row.get(2)?,
                    role: row.get(3)?,
                    payload: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = self.conexao().prepare(
                "SELECT id, conversation_id, seq, role, payload, created_at
                 FROM messages
                 WHERE conversation_id = ?1
                 ORDER BY seq DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![conversation_id, limit_i64], |row| {
                Ok(MessageRecord {
                    id: row.get(0)?,
                    conversation_id: row.get(1)?,
                    seq: row.get(2)?,
                    role: row.get(3)?,
                    payload: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        out.reverse();
        Ok(out)
    }

    /// Salva o diff de um arquivo deduplicando o conteúdo por hash em `content_blobs`.
    pub fn save_message_diff(
        &self,
        message_id: &str,
        file_path: &str,
        before: Option<&str>,
        after: Option<&str>,
    ) -> StoreResult<MessageDiffMeta> {
        let before_hash = if let Some(text) = before {
            let h = content_hash(text);
            self.conexao().execute(
                "INSERT OR IGNORE INTO content_blobs (hash, content) VALUES (?1, ?2)",
                params![h, text],
            )?;
            Some(h)
        } else {
            None
        };
        let after_hash = if let Some(text) = after {
            let h = content_hash(text);
            self.conexao().execute(
                "INSERT OR IGNORE INTO content_blobs (hash, content) VALUES (?1, ?2)",
                params![h, text],
            )?;
            Some(h)
        } else {
            None
        };
        let (added_lines, removed_lines) = count_diff_lines(before, after);
        self.conexao().execute(
            "INSERT INTO message_diffs (message_id, file_path, added_lines, removed_lines, before_hash, after_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(message_id, file_path) DO UPDATE SET
               added_lines = excluded.added_lines,
               removed_lines = excluded.removed_lines,
               before_hash = excluded.before_hash,
               after_hash = excluded.after_hash",
            params![
                message_id,
                file_path,
                added_lines,
                removed_lines,
                before_hash,
                after_hash
            ],
        )?;
        Ok(MessageDiffMeta {
            message_id: message_id.to_string(),
            file_path: file_path.to_string(),
            added_lines,
            removed_lines,
        })
    }

    pub fn list_message_diffs_meta(&self, message_id: &str) -> StoreResult<Vec<MessageDiffMeta>> {
        let mut stmt = self.conexao().prepare(
            "SELECT message_id, file_path, added_lines, removed_lines
             FROM message_diffs
             WHERE message_id = ?1
             ORDER BY file_path ASC",
        )?;
        let rows = stmt.query_map(params![message_id], |row| {
            Ok(MessageDiffMeta {
                message_id: row.get(0)?,
                file_path: row.get(1)?,
                added_lines: row.get(2)?,
                removed_lines: row.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Busca o conteúdo completo de um diff sob demanda quando o arquivo é aberto.
    pub fn get_message_diff_content(
        &self,
        message_id: &str,
        file_path: &str,
    ) -> StoreResult<Option<MessageDiffContent>> {
        let mut stmt = self.conexao().prepare(
            "SELECT d.message_id, d.file_path, d.added_lines, d.removed_lines, b1.content, b2.content
             FROM message_diffs d
             LEFT JOIN content_blobs b1 ON b1.hash = d.before_hash
             LEFT JOIN content_blobs b2 ON b2.hash = d.after_hash
             WHERE d.message_id = ?1 AND d.file_path = ?2",
        )?;
        let mut rows = stmt.query_map(params![message_id, file_path], |row| {
            Ok(MessageDiffContent {
                message_id: row.get(0)?,
                file_path: row.get(1)?,
                added_lines: row.get(2)?,
                removed_lines: row.get(3)?,
                before: row.get(4)?,
                after: row.get(5)?,
            })
        })?;
        match rows.next() {
            Some(r) => Ok(Some(r?)),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_messages_and_pagination_work() {
        let store = Store::open_in_memory().expect("store");
        store
            .upsert_conversation(&ConversationRecord {
                id: "chat:1".into(),
                kind: "chat".into(),
                title: "Teste".into(),
                project_root: None,
                updated_at: 100,
            })
            .expect("conv");

        for seq in 1..=5 {
            store
                .upsert_message(&MessageRecord {
                    id: format!("m{seq}"),
                    conversation_id: "chat:1".into(),
                    seq,
                    role: "user".into(),
                    payload: format!(r#"{{"text":"msg {seq}"}}"#),
                    created_at: 100 + seq,
                })
                .expect("msg");
        }

        let page1 = store.list_messages_page("chat:1", None, 2).expect("page1");
        assert_eq!(page1.len(), 2);
        assert_eq!(page1[0].seq, 4);
        assert_eq!(page1[1].seq, 5);

        let page2 = store
            .list_messages_page("chat:1", Some(4), 2)
            .expect("page2");
        assert_eq!(page2.len(), 2);
        assert_eq!(page2[0].seq, 2);
        assert_eq!(page2[1].seq, 3);
    }

    #[test]
    fn diffs_are_deduplicated_by_hash_and_loaded_on_demand() {
        let store = Store::open_in_memory().expect("store");
        store
            .upsert_conversation(&ConversationRecord {
                id: "project:/tmp/demo".into(),
                kind: "project".into(),
                title: "demo".into(),
                project_root: Some("/tmp/demo".into()),
                updated_at: 100,
            })
            .expect("conv");
        store
            .upsert_message(&MessageRecord {
                id: "m1".into(),
                conversation_id: "project:/tmp/demo".into(),
                seq: 1,
                role: "assistant".into(),
                payload: "{}".into(),
                created_at: 101,
            })
            .expect("m1");
        store
            .upsert_message(&MessageRecord {
                id: "m2".into(),
                conversation_id: "project:/tmp/demo".into(),
                seq: 2,
                role: "assistant".into(),
                payload: "{}".into(),
                created_at: 102,
            })
            .expect("m2");

        let meta1 = store
            .save_message_diff("m1", "src/lib.rs", Some("a\nb\n"), Some("a\nc\nd\n"))
            .expect("diff1");
        assert_eq!(meta1.added_lines, 2);
        assert_eq!(meta1.removed_lines, 1);

        // Salvar o mesmo conteúdo em outra mensagem não duplica em content_blobs.
        store
            .save_message_diff("m2", "src/lib.rs", Some("a\nb\n"), Some("a\nc\nd\n"))
            .expect("diff2");

        let blob_count: i64 = store
            .conexao()
            .query_row("SELECT COUNT(*) FROM content_blobs", [], |r| r.get(0))
            .expect("count");
        assert_eq!(blob_count, 2);

        let loaded = store
            .get_message_diff_content("m1", "src/lib.rs")
            .expect("load")
            .expect("exists");
        assert_eq!(loaded.before.as_deref(), Some("a\nb\n"));
        assert_eq!(loaded.after.as_deref(), Some("a\nc\nd\n"));
    }
}
