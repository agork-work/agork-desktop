//! Persistência incremental de conversas, mensagens paginadas e diffs deduplicados por hash.

use rusqlite::params;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Store, StoreError, StoreResult};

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

fn content_hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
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
    /// Aplica somente mensagens novas ou alteradas em uma transação.
    /// A sequência é atribuída pelo banco para evitar colisões entre instâncias.
    pub fn apply_conversation_changes(
        &mut self,
        conv: &ConversationRecord,
        messages: &[MessageRecord],
        deleted: &[String],
        migrate_only: bool,
    ) -> StoreResult<bool> {
        self.apply_conversation_changes_checked(conv, messages, deleted, migrate_only, None, None)
    }

    /// Verifica o conteúdo anterior antes de alterar mensagens de outra instância.
    pub fn apply_conversation_changes_checked(
        &mut self,
        conv: &ConversationRecord,
        messages: &[MessageRecord],
        deleted: &[String],
        migrate_only: bool,
        expected: Option<&std::collections::BTreeMap<String, String>>,
        order: Option<(&[String], &[String])>,
    ) -> StoreResult<bool> {
        self.apply_conversation_changes_guarded(
            conv,
            messages,
            deleted,
            migrate_only,
            expected,
            order,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_conversation_changes_guarded(
        &mut self,
        conv: &ConversationRecord,
        messages: &[MessageRecord],
        deleted: &[String],
        migrate_only: bool,
        expected: Option<&std::collections::BTreeMap<String, String>>,
        order: Option<(&[String], &[String])>,
        expected_title: Option<&str>,
    ) -> StoreResult<bool> {
        use rusqlite::{OptionalExtension, TransactionBehavior};
        let tx = self
            .conexao_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let migrated = tx
            .query_row(
                "SELECT 1 FROM history_migrations WHERE source_id = ?1",
                params![conv.id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if migrate_only && migrated {
            return Ok(false);
        }
        if let Some(title) = expected_title {
            let existing: Option<String> = tx
                .query_row(
                    "SELECT title FROM conversations WHERE id = ?1",
                    params![conv.id],
                    |row| row.get(0),
                )
                .optional()?;
            if existing
                .as_deref()
                .is_some_and(|current| current != title && current != conv.title)
            {
                return Err(StoreError::HistoryConflict);
            }
        }
        if let Some(expected) = expected {
            for msg in messages {
                let existing: Option<(String, String)> = tx
                    .query_row(
                        "SELECT conversation_id, payload FROM messages WHERE id = ?1",
                        params![msg.id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                if let Some((owner, payload)) = existing {
                    if owner != conv.id
                        || (payload != msg.payload && expected.get(&msg.id) != Some(&payload))
                    {
                        return Err(StoreError::HistoryConflict);
                    }
                } else if expected.contains_key(&msg.id) {
                    return Err(StoreError::HistoryConflict);
                }
            }
            for id in deleted {
                let existing: Option<String> = tx
                    .query_row(
                        "SELECT payload FROM messages WHERE id = ?1 AND conversation_id = ?2",
                        params![id, conv.id],
                        |row| row.get(0),
                    )
                    .optional()?;
                if existing.is_some() && existing.as_ref() != expected.get(id) {
                    return Err(StoreError::HistoryConflict);
                }
            }
        }
        tx.execute(
            "INSERT INTO conversations (id, kind, title, project_root, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET title=CASE WHEN ?6 THEN excluded.title ELSE conversations.title END,
               updated_at=MAX(conversations.updated_at, excluded.updated_at)",
            params![
                conv.id,
                conv.kind,
                conv.title,
                conv.project_root,
                conv.updated_at,
                expected.is_none() || expected_title.is_some()
            ],
        )?;
        for msg in messages {
            if msg.conversation_id != conv.id {
                return Err(rusqlite::Error::InvalidQuery.into());
            }
            let changed = tx.execute(
                "INSERT INTO messages (id, conversation_id, seq, role, payload, created_at)
                 VALUES (?1, ?2, (SELECT COALESCE(MAX(seq), 0) + 1 FROM messages WHERE conversation_id = ?2), ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET role=excluded.role, payload=excluded.payload
                 WHERE messages.conversation_id=excluded.conversation_id",
                params![msg.id, conv.id, msg.role, msg.payload, msg.created_at],
            )?;
            if changed == 0 {
                return Err(rusqlite::Error::InvalidQuery.into());
            }
        }
        for id in deleted {
            tx.execute(
                "DELETE FROM messages WHERE id = ?1 AND conversation_id = ?2",
                params![id, conv.id],
            )?;
        }
        if let Some((before, after)) = order {
            use std::collections::HashSet;
            let before_set: HashSet<&str> = before.iter().map(String::as_str).collect();
            let after_set: HashSet<&str> = after.iter().map(String::as_str).collect();
            if before_set.len() != before.len() || after_set.len() != after.len() {
                return Err(rusqlite::Error::InvalidQuery.into());
            }
            let existing: Vec<String> = {
                let mut statement = tx.prepare(
                    "SELECT id FROM messages WHERE conversation_id = ?1 ORDER BY seq, rowid",
                )?;
                let rows = statement.query_map(params![conv.id], |row| row.get(0))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            let existing_set: HashSet<&str> = existing.iter().map(String::as_str).collect();
            if !after_set.is_subset(&existing_set) {
                return Err(rusqlite::Error::InvalidQuery.into());
            }
            let observed: Vec<&str> = existing
                .iter()
                .map(String::as_str)
                .filter(|id| before_set.contains(id))
                .collect();
            let expected_order: Vec<&str> = before
                .iter()
                .map(String::as_str)
                .filter(|id| existing_set.contains(id))
                .collect();
            if observed != expected_order {
                return Err(StoreError::HistoryConflict);
            }
            // Uma página carregada pode conter apenas parte da conversa. Preserve as
            // posições das mensagens fora dela ao reordenar o subconjunto conhecido.
            let mut ordered = after.iter();
            let reordered = existing.iter().map(|id| {
                if after_set.contains(id.as_str()) {
                    ordered.next().unwrap_or(id)
                } else {
                    id
                }
            });
            for (index, id) in reordered.enumerate() {
                tx.execute("UPDATE messages SET seq = ?1 WHERE id = ?2 AND conversation_id = ?3 AND seq != ?1",
                    params![index as i64 + 1, id, conv.id])?;
            }
        }
        tx.execute(
            "INSERT OR IGNORE INTO history_migrations (source_id) VALUES (?1)",
            params![conv.id],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn delete_conversation(&mut self, id: &str) -> StoreResult<()> {
        let tx = self.conexao_mut().transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO history_migrations (source_id) VALUES (?1)",
            params![id],
        )?;
        tx.execute("DELETE FROM conversations WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn marcar_historico_restaurado(&self, id: &str) -> StoreResult<()> {
        self.conexao().execute(
            "INSERT OR IGNORE INTO history_migrations (source_id) VALUES (?1)",
            params![id],
        )?;
        Ok(())
    }

    pub fn history_migrated(&self, id: &str) -> StoreResult<bool> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conexao()
            .query_row(
                "SELECT 1 FROM history_migrations WHERE source_id = ?1",
                params![id],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Guarda conteúdo uma única vez, independentemente da mensagem que o referencia.
    pub fn save_content_blob(&self, content: &str) -> StoreResult<String> {
        let hash = content_hash(content);
        self.conexao().execute(
            "INSERT OR IGNORE INTO content_blobs (hash, content) VALUES (?1, ?2)",
            params![hash, content],
        )?;
        Ok(hash)
    }

    pub fn get_content_blob(&self, hash: &str) -> StoreResult<Option<String>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conexao()
            .query_row(
                "SELECT content FROM content_blobs WHERE hash = ?1",
                params![hash],
                |row| row.get(0),
            )
            .optional()?)
    }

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
        let alteradas = self.conexao().execute(
            "INSERT INTO messages (id, conversation_id, seq, role, payload, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
               seq = excluded.seq,
               role = excluded.role,
               payload = excluded.payload
             WHERE messages.conversation_id = excluded.conversation_id",
            params![
                msg.id,
                msg.conversation_id,
                msg.seq,
                msg.role,
                msg.payload,
                msg.created_at
            ],
        )?;
        if alteradas == 0 {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
        Ok(())
    }

    /// Mescla uma mensagem restaurada sem criar posições repetidas na conversa existente.
    pub fn mesclar_mensagem_restaurada(&self, msg: &MessageRecord) -> StoreResult<()> {
        let alteradas = self.conexao().execute(
            "INSERT INTO messages (id, conversation_id, seq, role, payload, created_at)
             VALUES (?1, ?2, (SELECT COALESCE(MAX(seq), 0) + 1 FROM messages WHERE conversation_id = ?2), ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET role=excluded.role, payload=excluded.payload
             WHERE messages.conversation_id=excluded.conversation_id",
            params![msg.id, msg.conversation_id, msg.role, msg.payload, msg.created_at],
        )?;
        if alteradas == 0 {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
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
        let before_hash = before
            .map(|text| self.save_content_blob(text))
            .transpose()?;
        let after_hash = after.map(|text| self.save_content_blob(text)).transpose()?;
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

    fn conversa_teste() -> ConversationRecord {
        ConversationRecord {
            id: "project:test".into(),
            kind: "project".into(),
            title: "Teste".into(),
            project_root: Some("test".into()),
            updated_at: 100,
        }
    }

    fn mensagem_teste(id: &str) -> MessageRecord {
        MessageRecord {
            id: id.into(),
            conversation_id: "project:test".into(),
            seq: 0,
            role: "assistant".into(),
            payload: format!(r#"{{"text":"{id}"}}"#),
            created_at: 100,
        }
    }

    #[test]
    fn migracao_e_atomica_e_exclusao_nao_reimporta_legado() {
        let mut store = Store::open_in_memory().expect("abre");
        let conv = conversa_teste();
        let good = mensagem_teste("a");
        let mut bad = mensagem_teste("b");
        bad.conversation_id = "outra".into();
        assert!(store
            .apply_conversation_changes(&conv, &[good.clone(), bad], &[], true)
            .is_err());
        assert!(!store.history_migrated(&conv.id).expect("consulta"));
        assert!(store
            .list_messages_page(&conv.id, None, 10)
            .expect("lista")
            .is_empty());
        assert!(store
            .apply_conversation_changes(&conv, &[good], &[], true)
            .expect("migra"));
        assert!(!store
            .apply_conversation_changes(&conv, &[mensagem_teste("b")], &[], true)
            .expect("repete"));
        assert_eq!(
            store
                .list_messages_page(&conv.id, None, 10)
                .expect("lista")
                .len(),
            1
        );
        store.delete_conversation(&conv.id).expect("exclui");
        assert!(!store
            .apply_conversation_changes(&conv, &[mensagem_teste("a")], &[], true)
            .expect("legado"));
        assert!(store
            .list_messages_page(&conv.id, None, 10)
            .expect("lista")
            .is_empty());
    }

    #[test]
    fn gravacoes_concorrentes_preservam_mensagens_e_paginas_apos_reabrir() {
        let dir = tempfile::tempdir().expect("pasta");
        let path = dir.path().join("history.db");
        let mut store = Store::open(&path).expect("abre");
        store
            .apply_conversation_changes(&conversa_teste(), &[], &[], true)
            .expect("inicia");
        drop(store);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let threads: Vec<_> = ["a", "b"]
            .into_iter()
            .map(|id| {
                let path = path.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    let mut store = Store::open(path).expect("abre conexão");
                    barrier.wait();
                    store
                        .apply_conversation_changes(
                            &conversa_teste(),
                            &[mensagem_teste(id)],
                            &[],
                            false,
                        )
                        .expect("grava");
                })
            })
            .collect();
        for thread in threads {
            thread.join().expect("finaliza");
        }
        let store = Store::open(&path).expect("reabre");
        let page = store
            .list_messages_page("project:test", None, 1)
            .expect("página");
        assert_eq!(page.len(), 1);
        let previous = store
            .list_messages_page("project:test", Some(page[0].seq), 1)
            .expect("anterior");
        assert_eq!(previous.len(), 1);
        assert_ne!(page[0].id, previous[0].id);
        assert_ne!(page[0].seq, previous[0].seq);
    }

    #[test]
    fn historico_reordenado_detecta_conflito_e_preserva_dados_apos_reabrir() {
        use std::collections::BTreeMap;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let conv = conversa_teste();
        let mut first = Store::open(&path).unwrap();
        let mut second = Store::open(&path).unwrap();
        let a = mensagem_teste("a");
        let b = mensagem_teste("b");
        let c = mensagem_teste("c");
        first
            .apply_conversation_changes_checked(
                &conv,
                &[a.clone(), b.clone(), c.clone()],
                &[],
                false,
                Some(&BTreeMap::new()),
                None,
            )
            .unwrap();
        let before = vec!["a".into(), "b".into(), "c".into()];
        let after = vec!["a".into(), "x".into(), "b".into(), "c".into()];
        first
            .apply_conversation_changes_checked(
                &conv,
                &[mensagem_teste("x")],
                &[],
                false,
                Some(&BTreeMap::new()),
                Some((&before, &after)),
            )
            .unwrap();

        let mut edited = a.clone();
        edited.payload = r#"{"text":"edited by first"}"#.into();
        let expected = BTreeMap::from([(a.id.clone(), a.payload.clone())]);
        first
            .apply_conversation_changes_checked(
                &conv,
                &[edited.clone()],
                &[],
                false,
                Some(&expected),
                None,
            )
            .unwrap();
        let mut stale = a.clone();
        stale.payload = r#"{"text":"stale edit"}"#.into();
        assert!(second
            .apply_conversation_changes_checked(
                &conv,
                &[mensagem_teste("new"), stale],
                &[],
                false,
                Some(&expected),
                None,
            )
            .is_err());
        assert!(second
            .apply_conversation_changes_checked(
                &conv,
                &[],
                std::slice::from_ref(&a.id),
                false,
                Some(&expected),
                None,
            )
            .is_err());
        second
            .apply_conversation_changes_checked(
                &conv,
                &[mensagem_teste("other")],
                &[],
                false,
                Some(&BTreeMap::new()),
                None,
            )
            .unwrap();
        drop(first);
        drop(second);
        let reopened = Store::open(&path).unwrap();
        let page = reopened.list_messages_page(&conv.id, None, 20).unwrap();
        assert_eq!(
            page.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["a", "x", "b", "c", "other"]
        );
        assert_eq!(page[0].payload, edited.payload);
        assert!(page.iter().all(|message| message.id != "new"));
    }

    #[test]
    fn pagina_parcial_preserva_mensagens_anteriores_ao_editar_e_reordenar() {
        use std::collections::BTreeMap;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let conv = conversa_teste();
        let mut store = Store::open(&path).unwrap();
        let original: Vec<_> = ["a", "b", "c", "d", "e"]
            .into_iter()
            .map(mensagem_teste)
            .collect();
        assert!(store
            .apply_conversation_changes(&conv, &original, &[], true)
            .unwrap());
        assert!(!store
            .apply_conversation_changes(&conv, &original, &[], true)
            .unwrap());
        let page = store.list_messages_page(&conv.id, None, 2).unwrap();
        assert_eq!(
            page.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["d", "e"]
        );
        let mut edited = page[0].clone();
        edited.payload = r#"{"text":"editada"}"#.into();
        let expected = BTreeMap::from([(edited.id.clone(), page[0].payload.clone())]);
        let before = vec!["d".into(), "e".into()];
        let after = vec!["e".into(), "d".into()];
        store
            .apply_conversation_changes_checked(
                &conv,
                &[edited],
                &[],
                false,
                Some(&expected),
                Some((&before, &after)),
            )
            .unwrap();
        drop(store);
        let reopened = Store::open(&path).unwrap();
        let all = reopened.list_messages_page(&conv.id, None, 10).unwrap();
        assert_eq!(
            all.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c", "e", "d"]
        );
        assert_eq!(all[4].payload, r#"{"text":"editada"}"#);
        assert!(reopened.history_migrated(&conv.id).unwrap());
    }

    #[test]
    fn falha_real_de_gravacao_reverte_lote_e_preserva_historico() {
        use std::collections::BTreeMap;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let conv = conversa_teste();
        let mut store = Store::open(&path).unwrap();
        store
            .apply_conversation_changes(&conv, &[mensagem_teste("original")], &[], false)
            .unwrap();
        store
            .conexao()
            .execute_batch(
                "CREATE TRIGGER fail_message BEFORE INSERT ON messages
             WHEN NEW.id = 'fail' BEGIN SELECT RAISE(ABORT, 'falha simulada'); END;",
            )
            .unwrap();
        assert!(store
            .apply_conversation_changes_checked(
                &conv,
                &[mensagem_teste("new"), mensagem_teste("fail")],
                &["original".into()],
                false,
                Some(&BTreeMap::from([(
                    "original".into(),
                    mensagem_teste("original").payload
                )])),
                None,
            )
            .is_err());
        drop(store);
        let reopened = Store::open(&path).unwrap();
        let messages = reopened.list_messages_page(&conv.id, None, 10).unwrap();
        assert_eq!(
            messages.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["original"]
        );
    }

    #[test]
    fn duas_instancias_editando_mesma_mensagem_nao_sobrescrevem() {
        use std::collections::BTreeMap;
        use std::sync::{Arc, Barrier};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let conv = conversa_teste();
        let original = mensagem_teste("shared");
        let mut store = Store::open(&path).unwrap();
        store
            .apply_conversation_changes(&conv, std::slice::from_ref(&original), &[], false)
            .unwrap();
        drop(store);
        let barrier = Arc::new(Barrier::new(2));
        let threads: Vec<_> = ["first", "second"]
            .into_iter()
            .map(|value| {
                let path = path.clone();
                let barrier = barrier.clone();
                let conv = conv.clone();
                let original = original.clone();
                std::thread::spawn(move || {
                    let mut store = Store::open(path).unwrap();
                    let expected =
                        BTreeMap::from([(original.id.clone(), original.payload.clone())]);
                    let mut edit = original;
                    edit.payload = value.into();
                    barrier.wait();
                    store.apply_conversation_changes_checked(
                        &conv,
                        &[edit],
                        &[],
                        false,
                        Some(&expected),
                        None,
                    )
                })
            })
            .collect();
        let results: Vec<_> = threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect();
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|result| matches!(result, Err(StoreError::HistoryConflict)))
                .count(),
            1
        );
        let reopened = Store::open(path).unwrap();
        let messages = reopened.list_messages_page(&conv.id, None, 10).unwrap();
        assert_eq!(messages.len(), 1);
        assert!(matches!(messages[0].payload.as_str(), "first" | "second"));
    }

    #[test]
    fn titulo_concorrente_nao_e_revertido_por_gravacao_de_mensagem() {
        use std::collections::BTreeMap;
        let mut store = Store::open_in_memory().unwrap();
        let original = conversa_teste();
        store
            .apply_conversation_changes(&original, &[], &[], false)
            .unwrap();
        let mut renamed = original.clone();
        renamed.title = "Renomeada".into();
        store
            .apply_conversation_changes_guarded(
                &renamed,
                &[],
                &[],
                false,
                Some(&BTreeMap::new()),
                None,
                Some(&original.title),
            )
            .unwrap();
        store
            .apply_conversation_changes_guarded(
                &original,
                &[mensagem_teste("new")],
                &[],
                false,
                Some(&BTreeMap::new()),
                None,
                None,
            )
            .unwrap();
        let mut stale = original.clone();
        stale.title = "Outro título".into();
        assert!(matches!(
            store.apply_conversation_changes_guarded(
                &stale,
                &[],
                &[],
                false,
                Some(&BTreeMap::new()),
                None,
                Some(&original.title),
            ),
            Err(StoreError::HistoryConflict)
        ));
        let title: String = store
            .conexao()
            .query_row(
                "SELECT title FROM conversations WHERE id = ?1",
                [&original.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(title, renamed.title);
    }

    #[test]
    fn blobs_persistem_uma_vez_e_sao_lidos_sob_demanda() {
        let dir = tempfile::tempdir().expect("pasta temporária");
        let path = dir.path().join("store.db");
        let hash = {
            let store = Store::open(&path).expect("abre");
            let hash = store.save_content_blob("conteúdo\n").expect("salva");
            assert_eq!(
                hash,
                store.save_content_blob("conteúdo\n").expect("deduplica")
            );
            let other = store.save_content_blob("").expect("salva arquivo vazio");
            assert_ne!(hash, other);
            let count: i64 = store
                .conexao()
                .query_row("SELECT COUNT(*) FROM content_blobs", [], |row| row.get(0))
                .expect("conta");
            assert_eq!(count, 2);
            hash
        };
        let store = Store::open(&path).expect("reabre");
        assert_eq!(
            store.get_content_blob(&hash).expect("lê").as_deref(),
            Some("conteúdo\n")
        );
        assert_eq!(
            store.get_content_blob("inexistente").expect("consulta"),
            None
        );
    }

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
