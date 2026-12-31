//! Sincronização de skills com o `agork-server` preservando cópia local em conflitos (#115).

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSkillManifestItem {
    pub slug: String,
    pub version: String,
    pub content: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSkillsSyncReport {
    pub updated: Vec<String>,
    pub backed_up_conflicts: Vec<String>,
}

/// Aplica um manifesto de skills vindas do `agork-server` em `skills_dir`.
/// Skills vindas do servidor recebem um marcador `.agork-cloud-source`, e caso exista uma
/// skill local com o mesmo nome e conteúdo diferente, uma cópia é salva em `SKILL.local-backup.md`.
pub fn sync_cloud_skills(
    skills_dir: &Path,
    items: &[CloudSkillManifestItem],
) -> Result<CloudSkillsSyncReport, String> {
    fs::create_dir_all(skills_dir).map_err(|e| e.to_string())?;
    let mut report = CloudSkillsSyncReport::default();

    for item in items {
        let slug = item.slug.trim();
        if slug.is_empty() || slug.contains('/') || slug.contains("..") {
            continue;
        }
        let dir = skills_dir.join(slug);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let skill_file = dir.join("SKILL.md");
        let marker_file = dir.join(".agork-cloud-source");

        if skill_file.exists() && !marker_file.exists() {
            if let Ok(existing) = fs::read_to_string(&skill_file) {
                if existing != item.content {
                    let backup = dir.join("SKILL.local-backup.md");
                    fs::write(&backup, existing).map_err(|e| e.to_string())?;
                    report.backed_up_conflicts.push(slug.to_string());
                }
            }
        }

        fs::write(&skill_file, &item.content).map_err(|e| e.to_string())?;
        fs::write(&marker_file, format!("agork-server:{}\n", item.version))
            .map_err(|e| e.to_string())?;
        report.updated.push(slug.to_string());
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_cloud_skills_backs_up_local_conflict_and_marks_remote() {
        let dir = std::env::temp_dir().join(format!("agork-cloud-sync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let local_skill_dir = dir.join("review");
        fs::create_dir_all(&local_skill_dir).unwrap();
        fs::write(local_skill_dir.join("SKILL.md"), "local custom content").unwrap();

        let report = sync_cloud_skills(
            &dir,
            &[CloudSkillManifestItem {
                slug: "review".into(),
                version: "1.2.0".into(),
                content: "remote server content".into(),
            }],
        )
        .expect("sync");

        assert_eq!(report.updated, vec!["review"]);
        assert_eq!(report.backed_up_conflicts, vec!["review"]);
        assert_eq!(
            fs::read_to_string(local_skill_dir.join("SKILL.md")).unwrap(),
            "remote server content"
        );
        assert_eq!(
            fs::read_to_string(local_skill_dir.join("SKILL.local-backup.md")).unwrap(),
            "local custom content"
        );
        assert!(local_skill_dir.join(".agork-cloud-source").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
