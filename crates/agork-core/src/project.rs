//! Projetos do agork: um diretório de trabalho no sistema de arquivos.
//!
//! Ao criar um projeto, o agork cria a pasta e o diretório `.agork/skills/`.
//! Caminhos dentro do projeto nunca saem da raiz.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Diretório de configuração do agork dentro de cada projeto.
pub const PROJECT_DIR: &str = ".agork";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub name: String,
    pub root: PathBuf,
    /// Configuração de autenticação Git pertencente apenas a este projeto.
    pub git_config: Option<ProjectGitConfig>,
    /// Preferências visuais locais do projeto.
    pub appearance: Option<ProjectAppearance>,
    /// Configurações de comportamento e segurança deste projeto.
    pub settings: ProjectSettings,
    /// O que o projeto é, nas palavras do usuário. Vai para o contexto dos agentes.
    pub description: Option<String>,
    /// Pastas do contexto fora da raiz (caminhos canônicos). Ficam no banco do app, nunca em
    /// `.agork/`: um repositório clonado não pode dar aos agentes acesso a outras pastas.
    pub directories: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AgentThreadCreationPolicy {
    /// Cria e inicia threads automaticamente, avisando na thread de origem.
    #[default]
    Auto,
    /// Mostra a proposta na thread de origem para aprovação antes de iniciar.
    Ask,
    /// Não oferece a ferramenta de criação de threads aos agentes.
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSettings {
    /// Quando `false` (padrão), agentes ficam restritos ao diretório do projeto e não pesquisam
    /// no disco local fora dele. Quando `true`, permite pesquisa no disco local quando solicitada
    /// explicitamente pelo usuário.
    #[serde(default)]
    pub allow_local_disk_search: bool,
    /// Política de criação de threads por agentes neste projeto (#180).
    #[serde(default)]
    pub agent_thread_creation: AgentThreadCreationPolicy,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAppearance {
    pub icon: String,
    pub color: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProjectGitConfig {
    pub protocol: Option<String>,
    pub ssh_key_paths: Vec<String>,
    pub ssh_host: Option<String>,
}

#[derive(Debug)]
pub enum ProjectError {
    /// O caminho escolhido não existe ou não é uma pasta.
    NotADirectory(PathBuf),
    /// Já existe algo com o nome do projeto no destino.
    AlreadyExists(PathBuf),
    /// Nome de projeto vazio ou com separador de caminho.
    InvalidName(String),
    /// Caminho relativo que sai da raiz do projeto (absoluto, `..` ou prefixo de disco).
    OutsideProject(String),
    Io(io::Error),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProjectError::NotADirectory(path) => {
                write!(f, "não é uma pasta: {}", path.display())
            }
            ProjectError::AlreadyExists(path) => {
                write!(f, "já existe: {}", path.display())
            }
            ProjectError::InvalidName(name) => {
                write!(f, "nome de projeto inválido: \"{name}\"")
            }
            ProjectError::OutsideProject(path) => {
                write!(f, "caminho fora do projeto: {path}")
            }
            ProjectError::Io(error) => write!(f, "erro de arquivo: {error}"),
        }
    }
}

impl std::error::Error for ProjectError {}

impl From<io::Error> for ProjectError {
    fn from(error: io::Error) -> Self {
        ProjectError::Io(error)
    }
}

impl Project {
    /// Abre uma pasta existente como projeto.
    pub fn open(path: &Path) -> Result<Project, ProjectError> {
        if !path.is_dir() {
            return Err(ProjectError::NotADirectory(path.to_path_buf()));
        }
        let root = fs::canonicalize(path)?;
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.display().to_string());
        let git_config = load_git_config(&root);
        let appearance = load_appearance(&root);
        let settings = load_project_settings(&root);
        Ok(Project {
            name,
            root,
            git_config,
            appearance,
            settings,
            description: None,
            directories: Vec::new(),
        })
    }

    /// Cria uma pasta nova `parent/name` como projeto, com a estrutura inicial do agork.
    pub fn create(parent: &Path, name: &str) -> Result<Project, ProjectError> {
        let name = validate_name(name)?;
        if !parent.is_dir() {
            return Err(ProjectError::NotADirectory(parent.to_path_buf()));
        }
        let root = parent.join(&name);
        if root.exists() {
            return Err(ProjectError::AlreadyExists(root));
        }
        fs::create_dir(&root)?;
        let root = fs::canonicalize(&root)?;
        fs::create_dir_all(root.join(PROJECT_DIR).join("skills"))?;
        let git_config = load_git_config(&root);
        let appearance = load_appearance(&root);
        let settings = load_project_settings(&root);
        Ok(Project {
            name,
            root,
            git_config,
            appearance,
            settings,
            description: None,
            directories: Vec::new(),
        })
    }

    pub fn save_git_config(
        &mut self,
        config: Option<ProjectGitConfig>,
    ) -> Result<(), ProjectError> {
        let directory = self.root.join(PROJECT_DIR);
        fs::create_dir_all(&directory)?;
        let path = directory.join("git.json");
        match &config {
            Some(config) => {
                let contents = serde_json::to_vec_pretty(config)
                    .map_err(|error| ProjectError::Io(io::Error::other(error)))?;
                let temporary = directory.join("git.json.tmp");
                fs::write(&temporary, contents)?;
                fs::rename(temporary, path)?;
            }
            None => match fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(ProjectError::Io(error)),
            },
        }
        self.git_config = config;
        Ok(())
    }

    pub fn save_appearance(
        &mut self,
        appearance: Option<ProjectAppearance>,
    ) -> Result<(), ProjectError> {
        let directory = self.root.join(PROJECT_DIR);
        fs::create_dir_all(&directory)?;
        let path = directory.join("appearance.json");
        match &appearance {
            Some(appearance) => {
                let contents = serde_json::to_vec_pretty(appearance)
                    .map_err(|error| ProjectError::Io(io::Error::other(error)))?;
                let temporary = directory.join("appearance.json.tmp");
                fs::write(&temporary, contents)?;
                fs::rename(temporary, path)?;
            }
            None => match fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(ProjectError::Io(error)),
            },
        }
        self.appearance = appearance;
        Ok(())
    }

    pub fn save_settings(&mut self, settings: ProjectSettings) -> Result<(), ProjectError> {
        let directory = self.root.join(PROJECT_DIR);
        fs::create_dir_all(&directory)?;
        let path = directory.join("settings.json");
        let contents = serde_json::to_vec_pretty(&settings)
            .map_err(|error| ProjectError::Io(io::Error::other(error)))?;
        let temporary = directory.join("settings.json.tmp");
        fs::write(&temporary, contents)?;
        fs::rename(temporary, path)?;
        self.settings = settings;
        Ok(())
    }

    /// Converte um caminho relativo ao projeto em caminho absoluto, recusando qualquer
    /// caminho que saia da raiz. Caminhos absolutos só valem dentro de uma pasta do contexto.
    pub fn resolve(&self, relative: &str) -> Result<PathBuf, ProjectError> {
        let outside = || ProjectError::OutsideProject(relative.to_string());
        let path = Path::new(relative);
        let (base, rest) = match self
            .directories
            .iter()
            .find_map(|directory| Some((directory, path.strip_prefix(directory).ok()?)))
        {
            Some((directory, rest)) => (directory, rest),
            None => (&self.root, path),
        };
        let mut resolved = base.clone();
        for component in rest.components() {
            match component {
                Component::Normal(part) => resolved.push(part),
                Component::CurDir => {}
                _ => return Err(outside()),
            }
        }
        if &resolved == base {
            return Err(outside());
        }
        Ok(resolved)
    }

    /// Pasta do contexto cujo caminho é exatamente `path`.
    pub fn context_directory(&self, path: &str) -> Option<&PathBuf> {
        self.directories
            .iter()
            .find(|directory| directory.as_path() == Path::new(path))
    }

    /// Diz se um caminho canônico está na raiz ou em uma pasta do contexto.
    pub fn contains(&self, canonical: &Path) -> bool {
        canonical.starts_with(&self.root)
            || self
                .directories
                .iter()
                .any(|directory| canonical.starts_with(directory))
    }

    /// Caminho exibido ao usuário, relativo ao projeto quando possível.
    pub fn display_path(&self, absolute: &Path) -> String {
        absolute
            .strip_prefix(&self.root)
            .map(|relative| relative.display().to_string())
            .unwrap_or_else(|_| absolute.display().to_string())
    }
}

fn load_git_config(root: &Path) -> Option<ProjectGitConfig> {
    let contents = fs::read(root.join(PROJECT_DIR).join("git.json")).ok()?;
    serde_json::from_slice(&contents).ok()
}

fn load_appearance(root: &Path) -> Option<ProjectAppearance> {
    let bytes = fs::read(root.join(PROJECT_DIR).join("appearance.json")).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn load_project_settings(root: &Path) -> ProjectSettings {
    fs::read(root.join(PROJECT_DIR).join("settings.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn validate_name(name: &str) -> Result<String, ProjectError> {
    let trimmed = name.trim();
    let invalid = trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains(['/', '\\', '\0']);
    if invalid {
        return Err(ProjectError::InvalidName(name.to_string()));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("agork-projeto-{label}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("cria diretório temporário");
        dir
    }

    #[test]
    fn criar_projeto_monta_estrutura_inicial() {
        let parent = temp_dir("criar");
        let project = Project::create(&parent, "meu-app").expect("cria projeto");

        assert_eq!(project.name, "meu-app");
        assert!(project.root.join(PROJECT_DIR).join("skills").is_dir());
        assert!(!project.root.join("AGENTS.md").exists());

        fs::remove_dir_all(&parent).ok();
    }

    #[test]
    fn criar_projeto_nao_sobrescreve_pasta_existente() {
        let parent = temp_dir("existente");
        fs::create_dir(parent.join("ja-existe")).expect("cria pasta");

        let result = Project::create(&parent, "ja-existe");
        assert!(matches!(result, Err(ProjectError::AlreadyExists(_))));

        fs::remove_dir_all(&parent).ok();
    }

    #[test]
    fn nome_invalido_e_recusado() {
        let parent = temp_dir("nome");
        for name in ["", "   ", ".", "..", "a/b", "a\\b"] {
            assert!(
                matches!(
                    Project::create(&parent, name),
                    Err(ProjectError::InvalidName(_))
                ),
                "nome deveria ser recusado: {name:?}"
            );
        }
        fs::remove_dir_all(&parent).ok();
    }

    #[test]
    fn abrir_pasta_inexistente_falha() {
        let missing =
            std::env::temp_dir().join(format!("agork-nao-existe-{}", uuid::Uuid::new_v4()));
        assert!(matches!(
            Project::open(&missing),
            Err(ProjectError::NotADirectory(_))
        ));
    }

    #[test]
    fn resolve_aceita_caminhos_dentro_do_projeto() {
        let parent = temp_dir("resolve");
        let project = Project::create(&parent, "app").expect("cria projeto");

        let path = project.resolve("src/main.rs").expect("caminho válido");
        assert_eq!(path, project.root.join("src").join("main.rs"));
        assert_eq!(
            project.resolve("./README.md").expect("caminho válido"),
            project.root.join("README.md")
        );

        fs::remove_dir_all(&parent).ok();
    }

    #[test]
    fn resolve_recusa_saida_da_raiz() {
        let parent = temp_dir("saida");
        let project = Project::create(&parent, "app").expect("cria projeto");

        for relative in ["../fora.txt", "src/../../fora.txt", "/etc/passwd", "", "."] {
            assert!(
                project.resolve(relative).is_err(),
                "caminho deveria ser recusado: {relative:?}"
            );
        }

        fs::remove_dir_all(&parent).ok();
    }

    #[test]
    fn resolve_aceita_apenas_pastas_do_contexto_fora_da_raiz() {
        let parent = temp_dir("contexto");
        let mut project = Project::create(&parent, "app").expect("cria projeto");
        let extra = fs::canonicalize(temp_dir("extra")).expect("canoniza");
        project.directories = vec![extra.clone()];

        let file = extra.join("src").join("a.rs");
        assert_eq!(
            project
                .resolve(&file.to_string_lossy())
                .expect("no contexto"),
            file
        );
        assert!(project.contains(&file));
        for path in [
            extra.to_string_lossy().into_owned(),
            extra.join("../fora").to_string_lossy().into_owned(),
            format!("{}-vizinho/a.rs", extra.display()),
            "/etc/passwd".to_owned(),
        ] {
            assert!(project.resolve(&path).is_err(), "deveria recusar: {path}");
        }

        fs::remove_dir_all(&parent).ok();
        fs::remove_dir_all(&extra).ok();
    }

    #[test]
    fn aparencia_antiga_com_tema_do_chat_continua_valida() {
        let appearance: ProjectAppearance =
            serde_json::from_str(r#"{"icon":"rocket","color":"blue","chatTheme":true}"#)
                .expect("lê o formato antigo");
        assert_eq!(appearance.icon, "rocket");
    }
}
