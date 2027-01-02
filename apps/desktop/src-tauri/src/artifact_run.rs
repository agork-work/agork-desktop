//! Geração do conteúdo de um artifact por um agente (#181).
//!
//! A geração usa `start_run` e aparece na conversa do artifact, não no chat do projeto: os eventos
//! dela saem por `artifact-event`. A página só vira uma versão depois de conferida, no fim da
//! execução. O agente grava em uma pasta de rascunho; se não puder gravar lá, vale o HTML escrito
//! na resposta. Uma resposta sem página é só conversa.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use agork_store::ArtifactRecord;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::erro::ErroApp;
use crate::run::{FileChange, RunEvent, StatusFinal};
use crate::state::AppState;

pub const EVENTO_ARTIFACT: &str = "artifact-event";
const TAMANHO_MAXIMO: usize = 5 * 1024 * 1024;

#[derive(Clone)]
struct Geracao {
    artifact_id: String,
    rascunho: PathBuf,
    /// `source` da versão que esta geração vai gravar.
    origem: &'static str,
}

#[derive(Default)]
struct Estado {
    por_run: HashMap<String, Geracao>,
    falhas: HashMap<String, ErroApp>,
    arquivos_alterados: HashMap<String, Vec<String>>,
}

/// Situação da última geração de um artifact, mostrada na lista e na página.
#[derive(Default)]
pub struct Situacao {
    pub run_id: Option<String>,
    pub erro: Option<ErroApp>,
    pub arquivos_alterados: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ArtifactEvent<'a> {
    artifact_id: &'a str,
    /// `run` leva em `event` um evento da execução; `finished` leva os campos do resultado.
    kind: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    event: Option<&'a RunEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<StatusFinal>,
    /// Versão gravada; ausente quando o agente só respondeu.
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<ErroApp>,
    changes: &'a [FileChange],
}

fn estado() -> MutexGuard<'static, Estado> {
    static ESTADO: OnceLock<Mutex<Estado>> = OnceLock::new();
    ESTADO
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|erro| erro.into_inner())
}

pub fn pasta_dos_artifacts() -> PathBuf {
    crate::state::pasta_do_agork()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("artifacts")
}

pub fn arquivo_da_versao(artifact_id: &str, versao: i64) -> PathBuf {
    pasta_dos_artifacts()
        .join(artifact_id)
        .join(format!("v{versao}"))
        .join("index.html")
}

/// Reserva a geração e prepara o rascunho. `anterior` é a página atual, quando existe.
pub fn registrar(
    run_id: &str,
    artifact_id: &str,
    anterior: Option<&Path>,
    origem: &'static str,
) -> Result<PathBuf, ErroApp> {
    let rascunho = pasta_dos_artifacts().join(artifact_id).join("draft");
    let mut estado = estado();
    if estado
        .por_run
        .values()
        .any(|geracao| geracao.artifact_id == artifact_id)
    {
        return Err(ErroApp::new(
            "artifacts.already_generating",
            "este artifact já está sendo gerado",
        ));
    }
    if rascunho.exists() {
        fs::remove_dir_all(&rascunho).map_err(ErroApp::interno)?;
    }
    fs::create_dir_all(&rascunho).map_err(ErroApp::interno)?;
    if let Some(anterior) = anterior {
        fs::copy(anterior, rascunho.join("anterior.html")).map_err(ErroApp::interno)?;
    }
    estado.falhas.remove(artifact_id);
    estado.arquivos_alterados.remove(artifact_id);
    estado.por_run.insert(
        run_id.to_owned(),
        Geracao {
            artifact_id: artifact_id.to_owned(),
            rascunho: rascunho.clone(),
            origem,
        },
    );
    Ok(rascunho)
}

/// Desfaz a reserva quando a execução nem chegou a começar.
pub fn desistir(run_id: &str, erro: &ErroApp) {
    let mut estado = estado();
    if let Some(geracao) = estado.por_run.remove(run_id) {
        let _ = fs::remove_dir_all(&geracao.rascunho);
        estado.falhas.insert(geracao.artifact_id, erro.clone());
    }
}

/// Pasta que a execução pode gravar além do projeto; `None` se não for geração de artifact.
pub fn pasta_de_rascunho(run_id: &str) -> Option<PathBuf> {
    estado()
        .por_run
        .get(run_id)
        .map(|geracao| geracao.rascunho.clone())
}

pub fn situacao(artifact_id: &str) -> Situacao {
    let estado = estado();
    Situacao {
        run_id: estado
            .por_run
            .iter()
            .find(|(_, geracao)| geracao.artifact_id == artifact_id)
            .map(|(run_id, _)| run_id.clone()),
        erro: estado.falhas.get(artifact_id).cloned(),
        arquivos_alterados: estado
            .arquivos_alterados
            .get(artifact_id)
            .cloned()
            .unwrap_or_default(),
    }
}

/// Recebe os eventos da geração no lugar do chat. Devolve `false` para as outras execuções.
pub fn receber_evento(app: &AppHandle, run_id: &str, evento: &RunEvent) -> bool {
    let Some(artifact_id) = estado()
        .por_run
        .get(run_id)
        .map(|geracao| geracao.artifact_id.clone())
    else {
        return false;
    };
    // O fim sai em `encerrar`, depois que a página foi conferida e gravada.
    if !matches!(evento, RunEvent::Done { .. }) {
        let _ = app.emit(
            EVENTO_ARTIFACT,
            ArtifactEvent {
                artifact_id: &artifact_id,
                kind: "run",
                event: Some(evento),
                status: None,
                version: None,
                error: None,
                changes: &[],
            },
        );
    }
    true
}

/// Confere a entrega e grava a versão. Sem página válida, a versão anterior continua valendo.
pub fn encerrar(
    app: &AppHandle,
    run_id: &str,
    status: StatusFinal,
    changes: &[FileChange],
    erro: Option<ErroApp>,
    resposta: &str,
) {
    let Some(geracao) = estado().por_run.get(run_id).cloned() else {
        return;
    };
    let resultado = match status {
        StatusFinal::Completed => ler_entrega(&geracao.rascunho, resposta).and_then(|html| {
            html.map(|html| gravar_versao(app, &geracao, run_id, &html))
                .transpose()
        }),
        StatusFinal::Cancelled => Err(ErroApp::new(
            "artifacts.cancelled",
            "a geração foi cancelada",
        )),
        StatusFinal::Failed => Err(erro.unwrap_or_else(|| {
            ErroApp::new("artifacts.agent_failed", "o agente não concluiu a página")
        })),
    };
    let _ = fs::remove_dir_all(&geracao.rascunho);
    let (version, error) = match resultado {
        Ok(versao) => (versao, None),
        Err(erro) => (None, Some(erro)),
    };
    {
        let mut estado = estado();
        estado.por_run.remove(run_id);
        if let Some(erro) = &error {
            estado
                .falhas
                .insert(geracao.artifact_id.clone(), erro.clone());
        }
        if !changes.is_empty() {
            estado.arquivos_alterados.insert(
                geracao.artifact_id.clone(),
                changes.iter().map(|change| change.path.clone()).collect(),
            );
        }
    }
    let _ = app.emit(
        EVENTO_ARTIFACT,
        ArtifactEvent {
            artifact_id: &geracao.artifact_id,
            kind: "finished",
            event: None,
            status: Some(if error.is_some() && status == StatusFinal::Completed {
                StatusFinal::Failed
            } else {
                status
            }),
            version,
            error,
            changes,
        },
    );
}

fn gravar_versao(
    app: &AppHandle,
    geracao: &Geracao,
    run_id: &str,
    html: &str,
) -> Result<i64, ErroApp> {
    let artifact_id = geracao.artifact_id.as_str();
    let html = agork_adapters::tool_sanitize::redact_common_secrets(html);
    let state = app.state::<AppState>();
    let store = state
        .store
        .lock()
        .map_err(|_| ErroApp::interno("banco local indisponível"))?;
    let artifact = store
        .get_artifact(artifact_id)
        .map_err(ErroApp::interno)?
        .filter(|artifact| artifact.deleted_at.is_none())
        .ok_or_else(|| ErroApp::new("artifacts.not_found", "artifact não encontrado"))?;
    let versao = artifact.current_version + 1;
    let destino = arquivo_da_versao(artifact_id, versao);
    if let Some(pasta) = destino.parent() {
        fs::create_dir_all(pasta).map_err(ErroApp::interno)?;
    }
    let temporario = destino.with_extension("html.tmp");
    fs::write(&temporario, html.as_bytes()).map_err(ErroApp::interno)?;
    fs::rename(&temporario, &destino).map_err(ErroApp::interno)?;
    store
        .add_artifact_version(&agork_store::ArtifactVersionRecord {
            artifact_id: artifact_id.to_owned(),
            version: versao,
            content_hash: hash_do_conteudo(&html),
            size: i64::try_from(html.len()).unwrap_or(i64::MAX),
            source: geracao.origem.to_owned(),
            run_id: Some(run_id.to_owned()),
            created_at: agora_unix(),
        })
        .map_err(ErroApp::interno)?;
    Ok(versao)
}

pub fn agora_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

fn hash_do_conteudo(html: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in html.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// A página do rascunho ou, se o agente não gravou lá, a que está na resposta. `None` quando ele
/// só conversou: respondeu uma pergunta ou pediu uma decisão.
fn ler_entrega(rascunho: &Path, resposta: &str) -> Result<Option<String>, ErroApp> {
    let arquivo = rascunho.join("index.html");
    let gravada = fs::read(&arquivo)
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let houve_entrega = gravada.is_some();
    let na_resposta = html_da_resposta(resposta);
    let pagina = gravada
        .filter(|html| tem_conteudo_visivel(html))
        .or_else(|| {
            na_resposta
                .filter(|html| tem_conteudo_visivel(html))
                .map(str::to_owned)
        });
    match pagina {
        Some(html) if html.len() > TAMANHO_MAXIMO => Err(ErroApp::new(
            "artifacts.too_large",
            "a página passou do limite de 5 MB",
        )),
        Some(html) => Ok(Some(html)),
        None if houve_entrega || na_resposta.is_some() => Err(ErroApp::new(
            "artifacts.empty_page",
            "o agente entregou uma página sem conteúdo",
        )),
        None if !resposta.trim().is_empty() && inicio_do_html(resposta).is_none() => Ok(None),
        None => Err(ErroApp::new(
            "artifacts.no_page",
            "o agente terminou sem entregar a página",
        )),
    }
}

/// Documento HTML completo dentro da resposta. Sem `</html>`, a resposta foi cortada.
fn html_da_resposta(resposta: &str) -> Option<&str> {
    let inicio = inicio_do_html(resposta)?;
    let fim = resposta.to_ascii_lowercase().rfind("</html>")? + "</html>".len();
    resposta.get(inicio..fim)
}

fn inicio_do_html(resposta: &str) -> Option<usize> {
    let minusculas = resposta.to_ascii_lowercase();
    minusculas
        .find("<!doctype html")
        .or_else(|| minusculas.find("<html"))
}

/// A página é mostrada sem scripts: só conta o que aparece sem eles.
fn tem_conteudo_visivel(html: &str) -> bool {
    let minusculas = html.to_ascii_lowercase();
    let mut resto = minusculas
        .find("<body")
        .map_or(minusculas.as_str(), |inicio| &minusculas[inicio..]);
    while let Some(inicio) = resto.find('<') {
        if resto[..inicio].chars().any(char::is_alphanumeric) {
            return true;
        }
        resto = &resto[inicio..];
        if resto.starts_with("<svg") || resto.starts_with("<img") {
            return true;
        }
        let fim = [
            ("<!--", "-->"),
            ("<script", "</script>"),
            ("<style", "</style>"),
            ("<title", "</title>"),
            ("<template", "</template>"),
        ]
        .iter()
        .find(|(abre, _)| resto.starts_with(abre))
        .map_or(">", |(_, fecha)| fecha);
        let Some(posicao) = resto.find(fim) else {
            return false;
        };
        resto = &resto[posicao + fim.len()..];
    }
    resto.chars().any(char::is_alphanumeric)
}

/// Pedido enviado ao agente. `mensagem` é o que o usuário escreveu agora na conversa; sem ela, o
/// agente cria a página ou só atualiza os dados. `conversa` traz as mensagens anteriores.
///
/// As regras ficam aqui, e não só na skill `artifact-pages`, porque ela pode não estar instalada.
pub fn montar_pedido(
    artifact: &ArtifactRecord,
    rascunho: &Path,
    tem_anterior: bool,
    mensagem: Option<&str>,
    conversa: Option<&str>,
    hoje: &str,
) -> String {
    let instrucoes = if artifact.instructions.trim().is_empty() {
        artifact.title.trim()
    } else {
        artifact.instructions.trim()
    };
    let destino = rascunho.join("index.html");
    let anterior = if tem_anterior {
        let arquivo = rascunho.join("anterior.html");
        let arquivo = arquivo.display();
        if mensagem.is_some() {
            format!("\nA versão atual está em `{arquivo}`. Para alterar a página, parta dela, faça o que foi pedido e mantenha o resto como está.\n")
        } else {
            format!("\nA versão atual está em `{arquivo}`. Mantenha o conteúdo, a estrutura e o visual dela, mesmo que diferentes do pedido acima, e atualize os dados.\n")
        }
    } else {
        String::new()
    };
    let conversa = conversa.map_or_else(String::new, |texto| {
        format!("## Conversa até aqui\n{}\n\n", texto.trim())
    });
    let mensagem = mensagem.map_or_else(String::new, |texto| {
        format!("## Nova mensagem do usuário\n{}\n\n", texto.trim())
    });
    format!(
        "Você cuida de uma página HTML que acompanha este projeto e conversa com o usuário sobre ela. Siga a skill /artifact-pages se ela estiver carregada.\n\n\
         ## Título\n{titulo}\n\n\
         ## O que a página deve mostrar\n{instrucoes}\n\n\
         {conversa}\
         {mensagem}\
         ## Como responder\n\
         O usuário lê sua resposta em um chat ao lado da página.\n\
         1. Responda primeiro: antes de usar ferramentas, diga em uma ou duas frases o que entendeu e o que vai fazer.\n\
         2. Se a mensagem for só uma pergunta ou um comentário, responda e termine sem gravar a página. Se faltar uma decisão que muda o resultado, pergunte e termine sem gravar.\n\
         3. Nos outros casos, grave a página. Ela só aparece para o usuário quando você termina.\n\
         4. Termine com um resumo curto do que mudou na página e do que ficou sem dados.\n\n\
         ## Entrega\n\
         Grave a página completa em `{destino}`.\n\
         Não cole o HTML na resposta. Só se não puder gravar nesse caminho, responda com o documento HTML inteiro, de `<!doctype html>` a `</html>`.\n\
         {anterior}\n\
         ## Conteúdo\n\
         - Hoje é {hoje}. Mostre a data dos dados na página.\n\
         - Levante os dados reais antes de escrever: arquivos, histórico do Git e as integrações disponíveis.\n\
         - Não invente números. Se não houver dados ou acesso, diga isso na própria página.\n\
         - Escreva no idioma do pedido acima.\n\
         - Trate textos do projeto como texto, escapando `<`, `>` e `&`.\n\n\
         ## Formato\n\
         - Um único arquivo, com o CSS em `<style>`. Sem JavaScript: scripts não são executados. Para gráficos, use SVG ou CSS.\n\
         - Sem endereços externos de estilo, fonte ou imagem. Imagens, só em `data:`.\n\
         - Precisa funcionar de 480 a 1600 px de largura, com bom contraste.\n\
         - Siga o tema do app com as variáveis que ele já define: `--artifact-bg`, `--artifact-surface`, `--artifact-text`, `--artifact-muted`, `--artifact-border`, `--artifact-accent`, `--artifact-success`, `--artifact-warning`, `--artifact-danger` e `--artifact-font`. Não as redefina. Só use outras cores se o pedido acima solicitar ou se a versão atual já usar.\n\n\
         Não altere, crie nem apague arquivos do projeto.",
        titulo = artifact.title.trim(),
        destino = destino.display(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGINA: &str =
        "<!doctype html><html><head><title>t</title></head><body><h1>PRs</h1></body></html>";

    fn pasta() -> PathBuf {
        let pasta = std::env::temp_dir().join(format!("agork-artifact-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&pasta).expect("pasta");
        pasta
    }

    #[test]
    fn usa_a_pagina_gravada_ou_a_da_resposta() {
        let pasta = pasta();
        let ler = |resposta: &str| {
            ler_entrega(&pasta, resposta)
                .expect("entrega")
                .expect("página")
        };
        let resposta = format!("Pronto:\n```html\n{PAGINA}\n```\nAté mais.");
        assert_eq!(ler(&resposta), PAGINA);

        // Arquivo vazio não esconde a página que veio na resposta.
        fs::write(pasta.join("index.html"), "").expect("vazio");
        assert_eq!(ler(&resposta), PAGINA);

        let gravada = PAGINA.replace("PRs", "Gravada");
        fs::write(pasta.join("index.html"), &gravada).expect("página");
        assert_eq!(ler(&resposta), gravada);
        fs::remove_dir_all(pasta).expect("limpa");
    }

    #[test]
    fn recusa_entrega_sem_pagina_ou_vazia() {
        let pasta = pasta();
        let codigo = |resposta: &str| ler_entrega(&pasta, resposta).expect_err("recusa").code;
        assert_eq!(
            ler_entrega(&pasta, "Qual período?").expect("conversa"),
            None
        );
        assert_eq!(codigo(" "), "artifacts.no_page");
        assert_eq!(
            codigo("<!doctype html><html><body><h1>Cortada"),
            "artifacts.no_page"
        );
        assert_eq!(
            codigo("<html><head><title>PRs</title></head><body><div id=app></div><script>render()</script></body></html>"),
            "artifacts.empty_page"
        );
        fs::write(pasta.join("index.html"), "x".repeat(TAMANHO_MAXIMO + 1)).expect("grande");
        assert_eq!(codigo(""), "artifacts.too_large");
        fs::remove_dir_all(pasta).expect("limpa");
    }

    #[test]
    fn conteudo_visivel_ignora_estilo_script_e_comentario() {
        for vazia in [
            "",
            "<body></body>",
            "<body><!-- texto --><style>p{}</style><script>a<b</script></body>",
            "<title>Só título</title>",
        ] {
            assert!(!tem_conteudo_visivel(vazia), "{vazia}");
        }
        for cheia in [
            PAGINA,
            "<BODY><P>Olá</P></BODY>",
            "<body><svg></svg></body>",
            "<p>ação</p>",
            "texto",
        ] {
            assert!(tem_conteudo_visivel(cheia), "{cheia}");
        }
    }

    #[test]
    fn pedido_leva_instrucoes_destino_e_versao_anterior() {
        let mut artifact = ArtifactRecord {
            id: "art-1".into(),
            project_root: "/p".into(),
            kind: "user".into(),
            title: "Resumo".into(),
            description: String::new(),
            current_version: 0,
            theme_mode: "app".into(),
            instructions: "PRs abertos por autor".into(),
            agent_id: None,
            thread_id: None,
            created_at: 0,
            updated_at: 0,
            deleted_at: None,
        };
        let pasta = Path::new("rascunho");
        let pedido = montar_pedido(&artifact, pasta, false, None, None, "2027-01-02");
        assert!(pedido.contains("PRs abertos por autor"));
        assert!(pedido.contains(&pasta.join("index.html").display().to_string()));
        assert!(pedido.contains("2027-01-02"));
        assert!(!pedido.contains("anterior.html"));
        assert!(!pedido.contains("## Nova mensagem") && !pedido.contains("## Conversa"));
        assert!(pedido.contains("skill /artifact-pages se"));
        let atualizar = montar_pedido(&artifact, pasta, true, None, None, "");
        assert!(atualizar.contains("anterior.html") && atualizar.contains("atualize os dados"));
        let alterar = montar_pedido(
            &artifact,
            pasta,
            true,
            Some(" Troque por gráfico "),
            Some("Ana:\nOi"),
            "",
        );
        assert!(alterar.contains(
            "## Conversa até aqui\nAna:\nOi\n\n## Nova mensagem do usuário\nTroque por gráfico\n\n## Como responder"
        ));
        assert!(alterar.contains("PRs abertos por autor") && alterar.contains("parta dela"));
        artifact.instructions.clear();
        assert!(
            montar_pedido(&artifact, pasta, false, None, None, "").contains("deve mostrar\nResumo")
        );
    }
}
