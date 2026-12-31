//! Leitura e escrita de arquivos dentro do projeto aberto.
//!
//! Toda entrada passa por `Project::resolve`, que recusa caminhos absolutos, `..` e qualquer
//! coisa que saia da raiz. Aqui só se acrescenta a listagem e a conversão de erros.

use std::fs;
use std::path::{Path, PathBuf};

use agork_core::Project;

use crate::dto::FileEntryDto;
use crate::erro::ErroApp;
use crate::state::pasta_de_arquivos_de_chat;

/// Nome de pasta que nunca aparece na listagem.
const PASTA_IGNORADA: &str = ".git";

fn caminho_e_imagem(caminho: &str) -> bool {
    PathBuf::from(caminho)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif"
            )
        })
}

/// Lista uma pasta do projeto. `""` é a raiz, que também mostra as outras pastas do contexto
/// (com caminho absoluto). Pastas vêm primeiro, depois ordem alfabética.
pub fn listar_pasta(projeto: &Project, caminho: &str) -> Result<Vec<FileEntryDto>, ErroApp> {
    let pasta = resolver(projeto, caminho)?;
    if !pasta.is_dir() {
        return Err(ErroApp::new(
            "files.not_a_directory",
            format!("não é uma pasta: {caminho}"),
        )
        .param("path", caminho));
    }
    let relativo = projeto.display_path(&pasta);

    let mut entradas = Vec::new();
    for entrada in fs::read_dir(&pasta).map_err(erro_de_arquivo)? {
        let entrada = entrada.map_err(erro_de_arquivo)?;
        let nome = entrada.file_name().to_string_lossy().into_owned();
        if nome == PASTA_IGNORADA {
            continue;
        }
        let path = if relativo.is_empty() {
            nome.clone()
        } else {
            format!("{relativo}/{nome}")
        };
        let is_dir = entrada.path().is_dir();
        entradas.push(FileEntryDto {
            name: nome,
            path,
            is_dir,
        });
    }
    if caminho.is_empty() {
        for diretorio in projeto.directories.iter().filter(|dir| dir.is_dir()) {
            entradas.push(FileEntryDto {
                name: diretorio
                    .file_name()
                    .map(|nome| nome.to_string_lossy().into_owned())
                    .unwrap_or_else(|| diretorio.display().to_string()),
                path: diretorio.display().to_string(),
                is_dir: true,
            });
        }
    }

    entradas.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entradas)
}

/// Lista imagens existentes no projeto, inclusive em subpastas (exceto `.git`).
pub fn listar_imagens(projeto: &Project) -> Result<Vec<FileEntryDto>, ErroApp> {
    fn visitar(
        projeto: &Project,
        pasta: &str,
        saida: &mut Vec<FileEntryDto>,
    ) -> Result<(), ErroApp> {
        let absoluto = if pasta.is_empty() {
            projeto.root.clone()
        } else {
            resolver(projeto, pasta)?
        };
        for entrada in fs::read_dir(&absoluto).map_err(erro_de_arquivo)? {
            let entrada = entrada.map_err(erro_de_arquivo)?;
            let nome = entrada.file_name().to_string_lossy().into_owned();
            if nome == PASTA_IGNORADA || entrada.file_type().map_err(erro_de_arquivo)?.is_symlink()
            {
                continue;
            }
            let relativo = if pasta.is_empty() {
                nome.clone()
            } else {
                format!("{pasta}/{nome}")
            };
            let tipo = entrada.file_type().map_err(erro_de_arquivo)?;
            if tipo.is_dir() {
                visitar(projeto, &relativo, saida)?;
            } else if tipo.is_file() && caminho_e_imagem(&relativo) {
                saida.push(FileEntryDto {
                    name: nome,
                    path: relativo,
                    is_dir: false,
                });
            }
        }
        Ok(())
    }

    let mut imagens = Vec::new();
    visitar(projeto, "", &mut imagens)?;
    Ok(imagens)
}

/// Lista imagens persistidas de chat e caminhos legados ainda existentes no diretório temporário.
pub fn listar_imagens_de_chat() -> Result<Vec<FileEntryDto>, ErroApp> {
    let base_persistente = pasta_de_arquivos_de_chat();
    let base_legada = std::env::temp_dir().join("agork-chat");
    let bases = [base_persistente, Some(base_legada)];
    let mut imagens = Vec::new();
    fn visitar(pasta: &Path, limite: &Path, saida: &mut Vec<FileEntryDto>) {
        let Ok(raiz_canonica) = limite.canonicalize() else {
            return;
        };
        let Ok(pasta_canonica) = pasta.canonicalize() else {
            return;
        };
        if !pasta_canonica.starts_with(&raiz_canonica) {
            return;
        }
        let Ok(entradas) = fs::read_dir(&pasta_canonica) else {
            return;
        };
        for entrada in entradas.flatten() {
            let arquivo = entrada.path();
            let Ok(tipo) = entrada.file_type() else {
                continue;
            };
            if tipo.is_dir() {
                visitar(&arquivo, limite, saida);
            } else if tipo.is_file() && caminho_e_imagem(&arquivo.to_string_lossy()) {
                // Depois da migração, só lista a cópia permanente do mesmo arquivo legado.
                if caminho_persistente_de_chat(&arquivo).is_none() {
                    saida.push(FileEntryDto {
                        name: entrada.file_name().to_string_lossy().into_owned(),
                        path: arquivo.to_string_lossy().into_owned(),
                        is_dir: false,
                    });
                }
            }
        }
    }
    for base in bases.into_iter().flatten() {
        let Ok(conversas) = fs::read_dir(&base) else {
            continue;
        };
        for conversa in conversas.flatten() {
            visitar(&conversa.path(), &base, &mut imagens);
        }
    }
    Ok(imagens)
}

/// Resolve um caminho salvo na antiga pasta temporária para sua cópia permanente equivalente.
pub fn caminho_persistente_de_chat(caminho: &Path) -> Option<PathBuf> {
    let base_persistente = pasta_de_arquivos_de_chat()?;
    let pasta_temporaria = std::env::temp_dir();
    let mut temporarias = vec![pasta_temporaria.join("agork-chat")];
    if let Ok(pasta_temporaria_canonica) = pasta_temporaria.canonicalize() {
        temporarias.push(pasta_temporaria_canonica.join("agork-chat"));
    }
    for raiz_legada in temporarias {
        let Ok(relativo) = caminho.strip_prefix(&raiz_legada) else {
            continue;
        };
        if relativo.components().any(|componente| {
            matches!(
                componente,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        }) {
            return None;
        }
        let candidato = base_persistente.join(relativo);
        return candidato.is_file().then_some(candidato);
    }
    None
}

/// Lê uma imagem de chat validando que ela fica sob `~/.agork/chat-assets` ou na antiga pasta temporária.
pub fn ler_imagem_de_chat(caminho: &str) -> Result<Vec<u8>, ErroApp> {
    let solicitada = PathBuf::from(caminho);
    let arquivo = solicitada
        .canonicalize()
        .ok()
        .or_else(|| {
            caminho_persistente_de_chat(&solicitada)?
                .canonicalize()
                .ok()
        })
        .ok_or_else(|| erro_de_arquivo(std::io::Error::from(std::io::ErrorKind::NotFound)))?;
    let bases_permitidas = [
        pasta_de_arquivos_de_chat().and_then(|base| base.canonicalize().ok()),
        std::env::temp_dir().join("agork-chat").canonicalize().ok(),
    ];
    let esta_no_chat = bases_permitidas
        .iter()
        .flatten()
        .any(|base| arquivo.starts_with(base));
    let metadata = fs::metadata(&arquivo).map_err(erro_de_arquivo)?;
    if !esta_no_chat
        || !metadata.is_file()
        || metadata.len() > 20 * 1024 * 1024
        || !caminho_e_imagem(&arquivo.to_string_lossy())
    {
        return Err(ErroApp::new(
            "files.invalid_image",
            "arquivo de imagem inválido",
        ));
    }
    fs::read(arquivo).map_err(erro_de_arquivo)
}

/// Lê uma imagem do projeto após validar que o caminho fica dentro da raiz.
pub fn ler_imagem(projeto: &Project, caminho: &str) -> Result<Vec<u8>, ErroApp> {
    let arquivo = resolver(projeto, caminho)?;
    let tipo = fs::symlink_metadata(&arquivo)
        .map_err(erro_de_arquivo)?
        .file_type();
    let canonical = arquivo.canonicalize().map_err(erro_de_arquivo)?;
    if tipo.is_symlink() || !canonical.starts_with(&projeto.root) {
        return Err(ErroApp::new(
            "files.invalid_image",
            "arquivo de imagem inválido",
        ));
    }
    if !canonical.is_file()
        || !canonical
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif"
                )
            })
    {
        return Err(ErroApp::new(
            "files.invalid_image",
            "arquivo de imagem inválido",
        ));
    }
    fs::read(canonical).map_err(erro_de_arquivo)
}

/// Lê uma imagem local referenciada na resposta de um agente, dentro do projeto ou da pasta
/// em que o Antigravity grava imagens geradas.
pub fn ler_imagem_de_resposta(
    caminho: &str,
    raiz_projeto: Option<&Path>,
) -> Result<Vec<u8>, ErroApp> {
    let solicitada = PathBuf::from(caminho);
    let mut permitidas = Vec::new();
    if let Some(raiz) = raiz_projeto.and_then(|root| root.canonicalize().ok()) {
        permitidas.push(raiz);
    }
    if let Some(home) = std::env::var_os("HOME") {
        let raiz_antigravity = PathBuf::from(home).join(".gemini/antigravity-cli/brain");
        if let Ok(raiz) = raiz_antigravity.canonicalize() {
            permitidas.push(raiz);
        }
    }
    let arquivo = solicitada
        .canonicalize()
        .ok()
        .filter(|arquivo| permitidas.iter().any(|raiz| arquivo.starts_with(raiz)))
        .or_else(|| localizar_imagem_com_nome_equivalente(&solicitada, &permitidas))
        .ok_or_else(|| {
            ErroApp::new(
                "files.invalid_image",
                "imagem não encontrada nas pastas permitidas",
            )
        })?;
    let metadata = fs::metadata(&arquivo).map_err(erro_de_arquivo)?;
    if !metadata.is_file()
        || metadata.len() > 20 * 1024 * 1024
        || !arquivo
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif"
                )
            })
    {
        return Err(ErroApp::new(
            "files.invalid_image",
            "arquivo de imagem inválido",
        ));
    }
    fs::read(arquivo).map_err(erro_de_arquivo)
}

/// Alguns agentes alteram underscores e espaços no nome do arquivo ao escrever o Markdown.
/// Se o caminho literal não existir, procura uma imagem na mesma pasta com o mesmo nome
/// alfanumérico, sem permitir que a busca saia das raízes já autorizadas.
fn localizar_imagem_com_nome_equivalente(
    solicitada: &Path,
    permitidas: &[PathBuf],
) -> Option<PathBuf> {
    let pasta = solicitada.parent()?.canonicalize().ok()?;
    if !permitidas.iter().any(|raiz| pasta.starts_with(raiz)) {
        return None;
    }
    let nome = solicitada.file_stem()?.to_string_lossy();
    let normalizar = |valor: &str| {
        valor
            .chars()
            .filter(|caractere| caractere.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let esperado = normalizar(&nome);
    let mut correspondencias = fs::read_dir(&pasta)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entrada| {
            let tipo = entrada.file_type().ok()?;
            if !tipo.is_file() {
                return None;
            }
            let caminho = entrada.path();
            let extensao = caminho.extension()?.to_str()?.to_ascii_lowercase();
            if !matches!(
                extensao.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif"
            ) {
                return None;
            }
            let stem = caminho.file_stem()?.to_string_lossy();
            (normalizar(&stem) == esperado).then_some(caminho)
        });
    let encontrada = correspondencias.next()?;
    if correspondencias.next().is_some() {
        return None;
    }
    let canonica = encontrada.canonicalize().ok()?;
    permitidas
        .iter()
        .any(|raiz| canonica.starts_with(raiz))
        .then_some(canonica)
}

/// Lê um arquivo de texto do projeto.
pub fn ler_arquivo(projeto: &Project, caminho: &str) -> Result<String, ErroApp> {
    let arquivo = projeto.resolve(caminho).map_err(erro_texto_projeto)?;
    fs::read_to_string(arquivo).map_err(erro_de_arquivo)
}

/// Grava um arquivo de texto no projeto, substituindo o conteúdo anterior.
pub fn gravar_arquivo(projeto: &Project, caminho: &str, conteudo: &str) -> Result<(), ErroApp> {
    let arquivo = projeto.resolve(caminho).map_err(erro_texto_projeto)?;
    fs::write(arquivo, conteudo).map_err(erro_de_arquivo)
}

/// Cria um arquivo vazio dentro de uma pasta existente do projeto sem sobrescrever conteúdo.
pub fn criar_arquivo(projeto: &Project, pasta: &str, nome: &str) -> Result<String, ErroApp> {
    let nome_path = Path::new(nome.trim());
    let nome = nome.trim();
    if nome.is_empty()
        || nome.contains(['/', '\\', '\0'])
        || nome_path.components().count() != 1
        || !matches!(
            nome_path.components().next(),
            Some(std::path::Component::Normal(_))
        )
    {
        return Err(ErroApp::new(
            "files.invalid_name",
            "informe um nome de arquivo válido",
        ));
    }
    let pasta_absoluta = resolver(projeto, pasta)?;
    let pasta_canonica = pasta_absoluta.canonicalize().map_err(erro_de_arquivo)?;
    if !projeto.contains(&pasta_canonica) || !pasta_canonica.is_dir() {
        return Err(ErroApp::new(
            "files.invalid_path",
            "a pasta de destino não é válida",
        ));
    }
    let caminho = pasta_canonica.join(nome_path);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&caminho)
        .map_err(erro_de_arquivo)?;
    Ok(projeto.display_path(&caminho))
}

/// Remove arquivo, link simbólico ou pasta do projeto.
pub fn excluir_item(projeto: &Project, caminho: &str) -> Result<(), ErroApp> {
    let absoluto = projeto.resolve(caminho).map_err(erro_texto_projeto)?;
    let metadados = fs::symlink_metadata(&absoluto).map_err(erro_de_arquivo)?;
    let pai = absoluto
        .parent()
        .ok_or_else(|| ErroApp::new("files.invalid_path", "caminho inválido"))?;
    let pai_canonico = pai.canonicalize().map_err(erro_de_arquivo)?;
    if !projeto.contains(&pai_canonico) {
        return Err(ErroApp::new(
            "files.invalid_path",
            "o caminho sai da pasta do projeto",
        ));
    }
    if metadados.file_type().is_symlink() || !metadados.is_dir() {
        fs::remove_file(absoluto).map_err(erro_de_arquivo)
    } else {
        fs::remove_dir_all(absoluto).map_err(erro_de_arquivo)
    }
}

/// Copia ou move um item para uma pasta existente do projeto, sem sobrescrever arquivos.
pub fn transferir_item(
    projeto: &Project,
    origem: &str,
    destino: &str,
    mover: bool,
) -> Result<String, ErroApp> {
    let origem_absoluta = projeto.resolve(origem).map_err(erro_texto_projeto)?;
    let destino_absoluto = resolver(projeto, destino)?;
    let origem_metadata = fs::symlink_metadata(&origem_absoluta).map_err(erro_de_arquivo)?;
    if origem_metadata.file_type().is_symlink() {
        return Err(ErroApp::new(
            "files.symlink_unsupported",
            "não é possível copiar ou recortar links simbólicos",
        ));
    }
    let origem_canonica = origem_absoluta.canonicalize().map_err(erro_de_arquivo)?;
    let destino_canonico = destino_absoluto.canonicalize().map_err(erro_de_arquivo)?;
    if !projeto.contains(&origem_canonica)
        || !projeto.contains(&destino_canonico)
        || !destino_canonico.is_dir()
    {
        return Err(ErroApp::new(
            "files.invalid_path",
            "origem ou destino fora do projeto",
        ));
    }
    if origem_metadata.is_dir() && destino_canonico.starts_with(&origem_canonica) {
        return Err(ErroApp::new(
            "files.destination_inside_source",
            "não é possível mover uma pasta para dentro dela mesma",
        ));
    }
    let nome = origem_canonica
        .file_name()
        .ok_or_else(|| ErroApp::new("files.invalid_path", "caminho de origem inválido"))?;
    let caminho_final = destino_canonico.join(nome);
    if caminho_final.exists() {
        return Err(ErroApp::new(
            "files.already_exists",
            "já existe um item com esse nome no destino",
        ));
    }
    if mover {
        fs::rename(&origem_canonica, &caminho_final).map_err(erro_de_arquivo)?;
    } else if origem_metadata.is_dir() {
        if let Err(erro) = copiar_pasta(&origem_canonica, &caminho_final) {
            let _ = fs::remove_dir_all(&caminho_final);
            return Err(erro);
        }
    } else {
        fs::copy(&origem_canonica, &caminho_final).map_err(erro_de_arquivo)?;
    }
    Ok(projeto.display_path(&caminho_final))
}

fn copiar_pasta(origem: &Path, destino: &Path) -> Result<(), ErroApp> {
    fs::create_dir(destino).map_err(erro_de_arquivo)?;
    for entrada in fs::read_dir(origem).map_err(erro_de_arquivo)? {
        let entrada = entrada.map_err(erro_de_arquivo)?;
        if entrada.file_name() == PASTA_IGNORADA {
            continue;
        }
        let metadata = entrada.file_type().map_err(erro_de_arquivo)?;
        if metadata.is_symlink() {
            continue;
        }
        let destino_item = destino.join(entrada.file_name());
        if metadata.is_dir() {
            copiar_pasta(&entrada.path(), &destino_item)?;
        } else if metadata.is_file() {
            fs::copy(entrada.path(), destino_item).map_err(erro_de_arquivo)?;
        }
    }
    Ok(())
}

/// Grava o plano de aprovação no diretório `plan` do projeto.
pub fn gravar_plano(projeto: &Project, conteudo: &str) -> Result<String, ErroApp> {
    let pasta = projeto.root.join("plan");
    fs::create_dir_all(&pasta).map_err(erro_de_arquivo)?;
    let nome = format!("plan-{}.md", chrono::Utc::now().format("%Y%m%d-%H%M%S-%f"));
    let caminho = format!("plan/{nome}");
    gravar_arquivo(projeto, &caminho, conteudo)?;
    Ok(caminho)
}

/// Caminho absoluto de uma pasta do projeto. `""` vale a raiz.
fn resolver(projeto: &Project, caminho: &str) -> Result<PathBuf, ErroApp> {
    if caminho.is_empty() {
        return Ok(projeto.root.clone());
    }
    if let Some(diretorio) = projeto.context_directory(caminho) {
        return Ok(diretorio.clone());
    }
    projeto.resolve(caminho).map_err(erro_texto_projeto)
}

fn erro_texto_projeto(erro: agork_core::ProjectError) -> ErroApp {
    ErroApp::from(erro)
}

fn erro_de_arquivo(erro: std::io::Error) -> ErroApp {
    ErroApp::new("files.io", format!("erro de arquivo: {erro}")).param("detail", erro)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projeto_temporario(rotulo: &str) -> (PathBuf, Project) {
        let pai =
            std::env::temp_dir().join(format!("agork-desktop-{rotulo}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&pai).expect("cria diretório temporário");
        let projeto = Project::create(&pai, "app").expect("cria projeto");
        (pai, projeto)
    }

    #[test]
    fn recusa_caminhos_que_saem_da_raiz() {
        let (pai, projeto) = projeto_temporario("traversal");
        fs::write(pai.join("segredo.txt"), "fora").expect("grava arquivo externo");

        for caminho in ["../segredo.txt", "src/../../segredo.txt", "/etc/passwd"] {
            assert!(
                listar_pasta(&projeto, caminho).is_err(),
                "listar: {caminho}"
            );
            assert!(ler_arquivo(&projeto, caminho).is_err(), "ler: {caminho}");
            assert!(
                gravar_arquivo(&projeto, caminho, "x").is_err(),
                "gravar: {caminho}"
            );
        }
        assert_eq!(
            fs::read_to_string(pai.join("segredo.txt")).expect("lê o externo"),
            "fora",
            "o arquivo externo não pode ser alterado"
        );

        fs::remove_dir_all(&pai).ok();
    }

    #[test]
    fn raiz_lista_pastas_primeiro_e_ignora_git() {
        let (pai, projeto) = projeto_temporario("listagem");
        fs::create_dir(projeto.root.join(".git")).expect("cria .git");
        fs::create_dir(projeto.root.join("src")).expect("cria src");
        fs::write(projeto.root.join("zeta.md"), "").expect("cria arquivo");
        fs::write(projeto.root.join("Alfa.md"), "").expect("cria arquivo");

        // `Project::create` já traz `.agork/` (pasta).
        let entradas = listar_pasta(&projeto, "").expect("lista a raiz");
        let nomes: Vec<(&str, bool)> = entradas
            .iter()
            .map(|e| (e.name.as_str(), e.is_dir))
            .collect();
        assert_eq!(
            nomes,
            vec![
                (".agork", true),
                ("src", true),
                ("Alfa.md", false),
                ("zeta.md", false),
            ]
        );
        assert_eq!(entradas[1].path, "src");

        fs::remove_dir_all(&pai).ok();
    }

    #[test]
    fn subpasta_lista_caminhos_relativos() {
        let (pai, projeto) = projeto_temporario("subpasta");
        fs::create_dir_all(projeto.root.join("src/modulos")).expect("cria pastas");
        fs::write(projeto.root.join("src/main.rs"), "fn main() {}").expect("cria arquivo");

        let entradas = listar_pasta(&projeto, "src").expect("lista src");
        let caminhos: Vec<&str> = entradas.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(caminhos, vec!["src/modulos", "src/main.rs"]);

        assert_eq!(
            ler_arquivo(&projeto, "src/main.rs").expect("lê"),
            "fn main() {}"
        );
        gravar_arquivo(&projeto, "src/main.rs", "fn main() { }").expect("grava");
        assert_eq!(
            ler_arquivo(&projeto, "src/main.rs").expect("lê de novo"),
            "fn main() { }"
        );

        fs::remove_dir_all(&pai).ok();
    }

    #[test]
    fn pastas_do_contexto_aparecem_na_raiz_e_podem_ser_lidas() {
        let (pai, mut projeto) = projeto_temporario("contexto");
        let extra = pai.canonicalize().expect("canoniza").join("api");
        fs::create_dir(&extra).expect("cria pasta");
        fs::write(extra.join("a.txt"), "oi").expect("grava");
        projeto.directories = vec![extra.clone()];

        let entrada = listar_pasta(&projeto, "")
            .expect("lista a raiz")
            .into_iter()
            .find(|entrada| entrada.name == "api")
            .expect("mostra a pasta do contexto");
        let filhos = listar_pasta(&projeto, &entrada.path).expect("lista o contexto");
        assert_eq!(filhos.len(), 1);
        assert_eq!(ler_arquivo(&projeto, &filhos[0].path).expect("lê"), "oi");
        assert!(
            excluir_item(&projeto, &entrada.path).is_err(),
            "a pasta do contexto em si não pode ser apagada"
        );

        fs::remove_dir_all(&pai).ok();
    }
}
