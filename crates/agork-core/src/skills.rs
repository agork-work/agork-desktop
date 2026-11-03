//! Skills no formato SKILL.md: leitura, descoberta e AGENTS.md padrão.
//!
//! Uma skill é uma pasta com um arquivo `SKILL.md`: frontmatter entre linhas `---`
//! (com `name` e `description`) seguido do corpo em markdown. Skills globais ficam em
//! `~/.agork/skills/`; essas skills são reutilizáveis por agentes em qualquer projeto.

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

const SKILL_FILE: &str = "SKILL.md";
const MAX_DEPTH_REPO: usize = 8;

/// Origem de uma skill descoberta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkillSource {
    Global,
    Project,
}

/// Skill descoberta no disco.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skill {
    /// Nome usado no comando `/nome-da-skill`.
    pub name: String,
    pub description: String,
    /// Corpo do SKILL.md, sem o frontmatter.
    pub body: String,
    /// Pasta da skill (a que contém o SKILL.md).
    pub path: PathBuf,
    pub source: SkillSource,
}

/// Conteúdo de um SKILL.md já validado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillMd {
    pub name: String,
    pub description: String,
    pub body: String,
}

/// Erros de leitura, descoberta e instalação de skills.
#[derive(Debug)]
pub enum SkillError {
    /// O arquivo não começa com a linha `---`.
    MissingFrontmatter,
    /// O frontmatter começa com `---` mas não tem a linha de fechamento.
    UnterminatedFrontmatter,
    /// Campo obrigatório ausente no frontmatter.
    MissingField(&'static str),
    /// Campo obrigatório presente mas vazio.
    EmptyField(&'static str),
    /// URL de repositório recusada (vazia ou começando com `-`, o que viraria opção do git).
    InvalidRepoUrl(String),
    /// Falha ao executar o `git clone`.
    GitFailed(String),
    /// Nenhuma pasta com SKILL.md válido foi encontrada.
    NoSkillsFound,
    /// Skills que já existem no destino e não podem ser sobrescritas sem autorização.
    AlreadyInstalled(Vec<String>),
    Io(io::Error),
}

impl fmt::Display for SkillError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SkillError::MissingFrontmatter => {
                f.write_str("SKILL.md sem frontmatter (o arquivo deve começar com ---)")
            }
            SkillError::UnterminatedFrontmatter => {
                f.write_str("frontmatter do SKILL.md não foi fechado com ---")
            }
            SkillError::MissingField(field) => {
                write!(f, "SKILL.md sem o campo obrigatório `{field}`")
            }
            SkillError::EmptyField(field) => write!(f, "campo `{field}` do SKILL.md está vazio"),
            SkillError::InvalidRepoUrl(url) => write!(f, "URL de repositório inválida: `{url}`"),
            SkillError::GitFailed(stderr) => write!(f, "git clone falhou: {stderr}"),
            SkillError::NoSkillsFound => {
                f.write_str("nenhuma skill (pasta com SKILL.md válido) encontrada")
            }
            SkillError::AlreadyInstalled(names) => write!(
                f,
                "skills já instaladas, use sobrescrever para substituir: {}",
                names.join(", ")
            ),
            SkillError::Io(err) => write!(f, "erro de arquivo: {err}"),
        }
    }
}

impl Error for SkillError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            SkillError::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for SkillError {
    fn from(err: io::Error) -> Self {
        SkillError::Io(err)
    }
}

/// Lê um SKILL.md: exige frontmatter com `name` e `description` não vazios.
/// Chaves desconhecidas são ignoradas. Aceita valores entre aspas simples ou duplas
/// e valores em bloco (`>` ou `|`) com linhas indentadas.
pub fn parse_skill_md(text: &str) -> Result<SkillMd, SkillError> {
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.lines().collect();

    if lines.first().map(|line| line.trim()) != Some("---") {
        return Err(SkillError::MissingFrontmatter);
    }
    let close = lines
        .iter()
        .skip(1)
        .position(|line| line.trim() == "---")
        .map(|index| index + 1)
        .ok_or(SkillError::UnterminatedFrontmatter)?;

    let fields = parse_frontmatter_fields(&lines[1..close]);

    let name = required_field(&fields, "name")?;
    let description = required_field(&fields, "description")?;
    let body = lines[close + 1..].join("\n").trim().to_string();

    Ok(SkillMd {
        name,
        description,
        body,
    })
}

fn required_field(
    fields: &HashMap<String, String>,
    key: &'static str,
) -> Result<String, SkillError> {
    let value = fields.get(key).ok_or(SkillError::MissingField(key))?;
    let value = value.trim();
    if value.is_empty() {
        return Err(SkillError::EmptyField(key));
    }
    Ok(value.to_string())
}

fn parse_frontmatter_fields(lines: &[&str]) -> HashMap<String, String> {
    let mut fields = HashMap::new();
    let mut index = 0;

    while index < lines.len() {
        let line = lines[index];
        index += 1;

        let is_top_level = !line.starts_with([' ', '\t'])
            && !line.trim().is_empty()
            && !line.trim_start().starts_with('#');
        if !is_top_level {
            continue;
        }
        let Some((key, raw)) = line.split_once(':') else {
            continue;
        };
        let raw = raw.trim();

        let value = if matches!(raw, "" | ">" | "|" | ">-" | "|-") {
            // Valor em bloco: junta as linhas indentadas seguintes.
            let mut parts = Vec::new();
            while index < lines.len()
                && (lines[index].starts_with([' ', '\t']) || lines[index].trim().is_empty())
            {
                let part = lines[index].trim();
                if !part.is_empty() {
                    parts.push(part);
                }
                index += 1;
            }
            let separator = if raw.starts_with('>') { " " } else { "\n" };
            parts.join(separator)
        } else {
            unquote(raw)
        };

        fields.insert(key.trim().to_string(), value);
    }

    fields
}

fn unquote(raw: &str) -> String {
    let bytes = raw.as_bytes();
    if raw.len() >= 2 {
        match (bytes[0], bytes[raw.len() - 1]) {
            (b'"', b'"') => return raw[1..raw.len() - 1].replace("\\\"", "\""),
            (b'\'', b'\'') => return raw[1..raw.len() - 1].to_string(),
            _ => {}
        }
    }
    raw.to_string()
}

/// Descobre skills nas pastas global e de projeto. Pastas sem SKILL.md válido são ignoradas.
/// Quando o nome é igual, a skill do projeto vence a global. Resultado ordenado por nome.
pub fn discover_skills(global_dir: &Path, project_dir: Option<&Path>) -> Vec<Skill> {
    let mut by_name: BTreeMap<String, Skill> = BTreeMap::new();

    for skill in read_skills_in(global_dir, SkillSource::Global) {
        by_name.entry(skill.name.clone()).or_insert(skill);
    }

    if let Some(project_dir) = project_dir {
        for skill in read_skills_in(project_dir, SkillSource::Project) {
            let already_from_project = matches!(
                by_name.get(&skill.name),
                Some(existing) if existing.source == SkillSource::Project
            );
            if !already_from_project {
                by_name.insert(skill.name.clone(), skill);
            }
        }
    }

    by_name.into_values().collect()
}

fn read_skills_in(root: &Path, source: SkillSource) -> Vec<Skill> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();

    dirs.into_iter()
        .filter_map(|dir| {
            let text = fs::read_to_string(dir.join(SKILL_FILE)).ok()?;
            let md = parse_skill_md(&text).ok()?;
            Some(Skill {
                name: md.name,
                description: md.description,
                body: md.body,
                path: dir,
                source,
            })
        })
        .collect()
}

/// Conteúdo padrão do AGENTS.md de um projeto novo.
pub fn default_agents_md() -> String {
    "# AGENTS.md\n\
\n\
Instruções para agentes de IA neste projeto.\n\
\n\
## Modo de desenvolvimento\n\
\n\
No modo de desenvolvimento, converse com o usuário e faça alterações somente quando ele solicitar.\n\
Para tarefas autorizadas no workspace, siga o workflow configurado: o primeiro agente prepara o plano, aguarda a aprovação do usuário e encaminha a tarefa aprovada ao próximo agente, que é responsável por implementar. Não comece a implementação durante o planejamento nem peça ao usuário para repetir a tarefa.\n\
\n\
Não aplique regras built-in adicionais. Skills associadas ao agente continuam ativas.\n\
\n\
Edite este arquivo para personalizar as instruções do projeto.\n"
        .to_string()
}

/// Cria o AGENTS.md padrão em `project_dir` só se ele não existir.
/// Retorna `true` se criou e `false` se já existia (nunca sobrescreve).
pub fn ensure_default_agents_md(project_dir: &Path) -> io::Result<bool> {
    let path = project_dir.join("AGENTS.md");
    let mut file = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        Err(err) => return Err(err),
    };
    io::Write::write_all(&mut file, default_agents_md().as_bytes())?;
    Ok(true)
}

/// Clona `repo_url` (raso) em um diretório temporário, copia as skills encontradas para
/// `dest_dir` e devolve os nomes instalados. Só copia arquivos: nada do repositório é executado.
/// Se alguma skill já existe no destino e `overwrite` é `false`, nada é copiado.
pub fn install_skills_from_repo(
    repo_url: &str,
    dest_dir: &Path,
    overwrite: bool,
) -> Result<Vec<String>, SkillError> {
    let location = RepoLocation::parse(repo_url)?;
    let repo_url = &location.clone_url;
    if repo_url.is_empty() || repo_url.starts_with('-') {
        return Err(SkillError::InvalidRepoUrl(repo_url.to_string()));
    }

    let workdir =
        TempDirGuard::new(std::env::temp_dir().join(format!("agork-skills-{}", Uuid::new_v4())));
    fs::create_dir_all(workdir.path())?;
    let clone_dir = workdir.path().join("repo");

    let mut clone = Command::new("git");
    clone.args(["clone", "--depth", "1", "--quiet"]);
    if let Some(branch) = &location.branch {
        clone.args(["--branch", branch]);
    }
    let output = clone
        .arg("--")
        .arg(repo_url)
        .arg(&clone_dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()?;
    if !output.status.success() {
        return Err(SkillError::GitFailed(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }

    let skill_root = location
        .subpath
        .as_deref()
        .map(|path| clone_dir.join(path))
        .unwrap_or(clone_dir);
    let skill_root = if skill_root.is_file() {
        skill_root.parent().unwrap_or(&skill_root)
    } else {
        &skill_root
    };
    copy_skills_from(skill_root, dest_dir, overwrite)
}

struct RepoLocation {
    clone_url: String,
    branch: Option<String>,
    subpath: Option<String>,
}

impl RepoLocation {
    fn parse(input: &str) -> Result<Self, SkillError> {
        let input = input.trim().trim_end_matches('/');
        if input.is_empty() || input.starts_with('-') {
            return Err(SkillError::InvalidRepoUrl(input.to_string()));
        }

        let clean_url = input.split(['?', '#']).next().unwrap_or(input);
        let github_path = clean_url
            .strip_prefix("https://github.com/")
            .or_else(|| clean_url.strip_prefix("http://github.com/"));
        let Some(path) = github_path else {
            return Ok(RepoLocation {
                clone_url: input.to_string(),
                branch: None,
                subpath: None,
            });
        };

        let parts: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
        if parts.len() < 2 {
            return Err(SkillError::InvalidRepoUrl(input.to_string()));
        }
        let repo_name = parts[1].strip_suffix(".git").unwrap_or(parts[1]);
        let repo_url = format!("https://github.com/{}/{}.git", parts[0], repo_name);
        let (branch, subpath) = if parts.len() >= 4 && matches!(parts[2], "tree" | "blob") {
            let branch = parts[3];
            let rest = &parts[4..];
            if branch.is_empty() || rest.iter().any(|part| *part == "." || *part == "..") {
                return Err(SkillError::InvalidRepoUrl(input.to_string()));
            }
            let subpath = if parts[2] == "blob" {
                if rest.last().copied() != Some(SKILL_FILE) {
                    return Err(SkillError::InvalidRepoUrl(input.to_string()));
                }
                rest[..rest.len() - 1].join("/")
            } else {
                rest.join("/")
            };
            (
                Some(branch.to_string()),
                (!subpath.is_empty()).then_some(subpath),
            )
        } else if parts.len() == 2 {
            (None, None)
        } else {
            return Err(SkillError::InvalidRepoUrl(input.to_string()));
        };

        Ok(RepoLocation {
            clone_url: repo_url,
            branch,
            subpath,
        })
    }
}

/// Copia para `dest_dir` cada pasta com SKILL.md válido encontrada em `src_root`.
/// Ignora symlinks e pastas ocultas (como `.git`). Devolve os nomes das pastas copiadas.
pub fn copy_skills_from(
    src_root: &Path,
    dest_dir: &Path,
    overwrite: bool,
) -> Result<Vec<String>, SkillError> {
    let mut found: BTreeMap<String, PathBuf> = BTreeMap::new();
    // Repositórios de uma única skill costumam ter o `SKILL.md` direto na raiz.
    if has_valid_skill(src_root) {
        let content = fs::read_to_string(src_root.join(SKILL_FILE))?;
        let skill = parse_skill_md(&content)?;
        found.insert(skill.name, src_root.to_path_buf());
    } else {
        for dir in find_skill_dirs(src_root, 0)? {
            let Some(name) = dir
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_string)
            else {
                continue;
            };
            found.entry(name).or_insert(dir);
        }
    }
    if found.is_empty() {
        return Err(SkillError::NoSkillsFound);
    }

    if !overwrite {
        let conflicts: Vec<String> = found
            .keys()
            .filter(|name| fs::symlink_metadata(dest_dir.join(name)).is_ok())
            .cloned()
            .collect();
        if !conflicts.is_empty() {
            return Err(SkillError::AlreadyInstalled(conflicts));
        }
    }

    fs::create_dir_all(dest_dir)?;
    let mut installed = Vec::new();
    for (name, src) in found {
        let target = dest_dir.join(&name);
        if fs::symlink_metadata(&target).is_ok() {
            remove_existing(&target)?;
        }
        copy_dir(&src, &target)?;
        installed.push(name);
    }
    Ok(installed)
}

fn find_skill_dirs(dir: &Path, depth: usize) -> Result<Vec<PathBuf>, SkillError> {
    if depth > MAX_DEPTH_REPO {
        return Ok(Vec::new());
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    entries.sort();

    let mut skill_dirs = Vec::new();
    for path in entries {
        let Ok(file_type) = fs::symlink_metadata(&path).map(|meta| meta.file_type()) else {
            continue;
        };
        if file_type.is_symlink() || !file_type.is_dir() || is_hidden(&path) {
            continue;
        }
        if has_valid_skill(&path) {
            skill_dirs.push(path);
        } else {
            skill_dirs.extend(find_skill_dirs(&path, depth + 1)?);
        }
    }
    Ok(skill_dirs)
}

fn has_valid_skill(dir: &Path) -> bool {
    fs::read_to_string(dir.join(SKILL_FILE))
        .map(|text| parse_skill_md(&text).is_ok())
        .unwrap_or(false)
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.starts_with('.'))
        .unwrap_or(false)
}

/// Copia a árvore sem seguir symlinks e sem copiar `.git`.
fn copy_dir(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let name = entry.file_name();
        if file_type.is_symlink() || name == ".git" {
            continue;
        }
        let target = dst.join(&name);
        if file_type.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn remove_existing(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Remove o diretório temporário ao sair de escopo, inclusive em caso de erro.
struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(path: PathBuf) -> Self {
        TempDirGuard { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Diretório temporário único, removido ao sair de escopo.
    struct Teste {
        raiz: PathBuf,
    }

    impl Teste {
        fn novo(nome: &str) -> Self {
            let raiz =
                std::env::temp_dir().join(format!("agork-teste-{}-{}", nome, Uuid::new_v4()));
            fs::create_dir_all(&raiz).expect("criar diretório de teste");
            Teste { raiz }
        }

        fn escrever(&self, relativo: &str, conteudo: &str) {
            let caminho = self.raiz.join(relativo);
            if let Some(pai) = caminho.parent() {
                fs::create_dir_all(pai).expect("criar pasta de teste");
            }
            fs::write(caminho, conteudo).expect("escrever arquivo de teste");
        }
    }

    impl Drop for Teste {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.raiz);
        }
    }

    fn skill_md(name: &str, description: &str) -> String {
        format!("---\nname: {name}\ndescription: {description}\n---\n\nCorpo de {name}.\n")
    }

    #[test]
    fn parse_valido_le_campos_e_corpo() {
        let texto = "---\nname: grill-me\ndescription: Entrevista o usuário\nlicense: MIT\n---\n\n# Grill me\n\nPasso a passo.\n";
        let md = parse_skill_md(texto).expect("deveria ser válido");
        assert_eq!(md.name, "grill-me");
        assert_eq!(md.description, "Entrevista o usuário");
        assert_eq!(md.body, "# Grill me\n\nPasso a passo.");
    }

    #[test]
    fn parse_sem_name_e_erro() {
        let texto = "---\ndescription: algo\n---\nCorpo";
        assert!(matches!(
            parse_skill_md(texto),
            Err(SkillError::MissingField("name"))
        ));
    }

    #[test]
    fn parse_sem_description_e_erro() {
        let texto = "---\nname: algo\n---\nCorpo";
        assert!(matches!(
            parse_skill_md(texto),
            Err(SkillError::MissingField("description"))
        ));
    }

    #[test]
    fn parse_com_valor_vazio_e_erro() {
        let texto = "---\nname: \"  \"\ndescription: ok\n---\n";
        assert!(matches!(
            parse_skill_md(texto),
            Err(SkillError::EmptyField("name"))
        ));
    }

    #[test]
    fn parse_sem_frontmatter_e_erro() {
        assert!(matches!(
            parse_skill_md("# Só corpo"),
            Err(SkillError::MissingFrontmatter)
        ));
        assert!(matches!(
            parse_skill_md("---\nname: a\ndescription: b\n"),
            Err(SkillError::UnterminatedFrontmatter)
        ));
    }

    #[test]
    fn parse_tolera_aspas_simples_e_duplas() {
        let texto = "---\nname: \"grill-me\"\ndescription: 'Entrevista: o usuário'\n---\n";
        let md = parse_skill_md(texto).expect("deveria ser válido");
        assert_eq!(md.name, "grill-me");
        assert_eq!(md.description, "Entrevista: o usuário");
    }

    #[test]
    fn parse_aceita_description_em_bloco() {
        let texto = "---\nname: x\ndescription: >\n  primeira linha\n  segunda linha\n---\n";
        let md = parse_skill_md(texto).expect("deveria ser válido");
        assert_eq!(md.description, "primeira linha segunda linha");
    }

    #[test]
    fn descoberta_projeto_sobrescreve_global_com_mesmo_nome() {
        let teste = Teste::novo("precedencia");
        teste.escrever("global/a/SKILL.md", &skill_md("a", "descrição global de a"));
        teste.escrever("global/b/SKILL.md", &skill_md("b", "descrição de b"));
        teste.escrever(
            "projeto/a/SKILL.md",
            &skill_md("a", "descrição do projeto para a"),
        );

        let skills = discover_skills(
            &teste.raiz.join("global"),
            Some(&teste.raiz.join("projeto")),
        );

        let nomes: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(nomes, vec!["a", "b"]);
        assert_eq!(skills[0].description, "descrição do projeto para a");
        assert_eq!(skills[0].source, SkillSource::Project);
        assert_eq!(skills[1].source, SkillSource::Global);
        assert_eq!(skills[0].path, teste.raiz.join("projeto/a"));
    }

    #[test]
    fn descoberta_ignora_pasta_sem_skill_md_e_invalida() {
        let teste = Teste::novo("ignora");
        teste.escrever("global/valida/SKILL.md", &skill_md("valida", "ok"));
        fs::create_dir_all(teste.raiz.join("global/sem-arquivo")).expect("criar pasta");
        teste.escrever("global/invalida/SKILL.md", "sem frontmatter nenhum");
        teste.escrever("global/arquivo-solto.md", &skill_md("solto", "não é pasta"));

        let skills = discover_skills(&teste.raiz.join("global"), None);

        let nomes: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(nomes, vec!["valida"]);
    }

    #[test]
    fn descoberta_com_pasta_inexistente_nao_quebra() {
        let teste = Teste::novo("inexistente");
        let skills = discover_skills(
            &teste.raiz.join("nao-existe"),
            Some(&teste.raiz.join("tambem-nao")),
        );
        assert!(skills.is_empty());
    }

    #[test]
    fn default_agents_md_define_chat_com_alteracoes_sob_solicitacao() {
        let texto = default_agents_md();
        assert!(texto.contains("converse com o usuário"));
        assert!(texto.contains("somente quando ele solicitar"));
        assert!(texto.contains("Não aplique regras built-in adicionais"));
        assert!(texto.contains("Skills associadas ao agente continuam ativas"));
        assert!(!texto.contains("grill me"));
        assert!(!texto.contains("system-design"));
    }

    #[test]
    fn agents_md_e_criado_uma_vez_e_nunca_sobrescrito() {
        let teste = Teste::novo("agents");
        assert!(ensure_default_agents_md(&teste.raiz).expect("criar"));
        let criado = fs::read_to_string(teste.raiz.join("AGENTS.md")).expect("ler");
        assert_eq!(criado, default_agents_md());

        teste.escrever("AGENTS.md", "conteúdo do usuário");
        assert!(!ensure_default_agents_md(&teste.raiz).expect("segunda chamada"));
        let depois = fs::read_to_string(teste.raiz.join("AGENTS.md")).expect("ler");
        assert_eq!(depois, "conteúdo do usuário");
    }

    #[test]
    fn copia_skills_de_pasta_local_e_respeita_sobrescrita() {
        let teste = Teste::novo("copia");
        teste.escrever(
            "repo/skills/grill-me/SKILL.md",
            &skill_md("grill-me", "entrevista"),
        );
        teste.escrever("repo/skills/grill-me/extra.md", "anexo");
        teste.escrever("repo/docs/README.md", "não é skill");
        teste.escrever("repo/.git/SKILL.md", &skill_md("oculta", "ignorada"));
        let destino = teste.raiz.join("destino");

        let instaladas =
            copy_skills_from(&teste.raiz.join("repo"), &destino, false).expect("primeira cópia");
        assert_eq!(instaladas, vec!["grill-me".to_string()]);
        assert!(destino.join("grill-me/SKILL.md").is_file());
        assert!(destino.join("grill-me/extra.md").is_file());

        let repetida = copy_skills_from(&teste.raiz.join("repo"), &destino, false);
        assert!(
            matches!(repetida, Err(SkillError::AlreadyInstalled(ref nomes)) if nomes == &["grill-me"])
        );

        teste.escrever(
            "repo/skills/grill-me/SKILL.md",
            &skill_md("grill-me", "versão nova"),
        );
        let sobrescrita =
            copy_skills_from(&teste.raiz.join("repo"), &destino, true).expect("sobrescrita");
        assert_eq!(sobrescrita, vec!["grill-me".to_string()]);
        let texto = fs::read_to_string(destino.join("grill-me/SKILL.md")).expect("ler");
        assert!(texto.contains("versão nova"));
    }

    #[test]
    fn importa_skill_com_skill_md_na_raiz_do_repositorio() {
        let teste = Teste::novo("raiz");
        teste.escrever(
            "repo/SKILL.md",
            &skill_md("revisao-rust", "Revisa código Rust"),
        );
        teste.escrever("repo/referencias.md", "arquivo auxiliar");
        let destino = teste.raiz.join("destino");

        let instaladas = copy_skills_from(&teste.raiz.join("repo"), &destino, false)
            .expect("skill na raiz deve ser encontrada");
        assert_eq!(instaladas, vec!["revisao-rust"]);
        assert!(destino.join("revisao-rust/SKILL.md").is_file());
        assert!(destino.join("revisao-rust/referencias.md").is_file());
    }

    #[test]
    fn reconhece_links_de_repositorio_pasta_e_arquivo_do_github() {
        let repo = RepoLocation::parse("https://github.com/acme/skills").expect("repo");
        assert_eq!(repo.clone_url, "https://github.com/acme/skills.git");
        assert_eq!(repo.branch, None);
        assert_eq!(repo.subpath, None);

        let pasta = RepoLocation::parse(
            "https://github.com/acme/skills/tree/main/skills/review?tab=readme",
        )
        .expect("link da pasta");
        assert_eq!(pasta.clone_url, "https://github.com/acme/skills.git");
        assert_eq!(pasta.branch.as_deref(), Some("main"));
        assert_eq!(pasta.subpath.as_deref(), Some("skills/review"));

        let arquivo =
            RepoLocation::parse("https://github.com/acme/skills/blob/main/skills/review/SKILL.md")
                .expect("link do arquivo");
        assert_eq!(arquivo.subpath.as_deref(), Some("skills/review"));
    }

    #[test]
    fn copia_sem_skills_e_erro() {
        let teste = Teste::novo("vazio");
        teste.escrever("repo/README.md", "nada aqui");
        let resultado =
            copy_skills_from(&teste.raiz.join("repo"), &teste.raiz.join("destino"), false);
        assert!(matches!(resultado, Err(SkillError::NoSkillsFound)));
    }

    #[cfg(unix)]
    #[test]
    fn copia_ignora_symlinks_para_fora_do_repositorio() {
        let teste = Teste::novo("symlink");
        teste.escrever("segredo.txt", "conteúdo fora do repositório");
        teste.escrever("repo/skill/SKILL.md", &skill_md("skill", "ok"));
        std::os::unix::fs::symlink(
            teste.raiz.join("segredo.txt"),
            teste.raiz.join("repo/skill/vaza.txt"),
        )
        .expect("criar symlink");
        let destino = teste.raiz.join("destino");

        copy_skills_from(&teste.raiz.join("repo"), &destino, false).expect("copiar");
        assert!(destino.join("skill/SKILL.md").is_file());
        assert!(!destino.join("skill/vaza.txt").exists());
    }

    #[test]
    fn instalacao_recusa_url_que_vira_opcao_do_git() {
        let teste = Teste::novo("url");
        let resultado =
            install_skills_from_repo("--upload-pack=touch x", &teste.raiz.join("destino"), false);
        assert!(matches!(resultado, Err(SkillError::InvalidRepoUrl(_))));
        assert!(matches!(
            install_skills_from_repo("  ", &teste.raiz, false),
            Err(SkillError::InvalidRepoUrl(_))
        ));
    }
}
