//! Baixa as skills padrão (`agork-work/skills`) a cada build para embuti-las no app.
//! Falhas de rede nunca quebram o build: mantém a última cópia local, se houver.
//! Defina `AGORK_SKIP_SKILLS_FETCH=1` para pular o download (ex.: builds offline).

use std::path::Path;
use std::process::Command;

const REPO: &str = "https://github.com/agork-work/skills.git";

fn main() {
    tauri_build::build();
    println!("cargo:rerun-if-env-changed=AGORK_SKIP_SKILLS_FETCH");
    let dir = Path::new("resources/default-skills");
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(".gitkeep"), "");
    if std::env::var_os("AGORK_SKIP_SKILLS_FETCH").is_some() {
        return;
    }
    let tmp = Path::new(&std::env::var("OUT_DIR").unwrap_or_else(|_| "target".into()))
        .join("skills-clone");
    let _ = std::fs::remove_dir_all(&tmp);
    let ok = Command::new("git")
        .args(["clone", "--depth", "1", "--quiet", REPO])
        .arg(&tmp)
        .env("GIT_TERMINAL_PROMPT", "0")
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let origem = tmp.join("skills");
    if !ok || !origem.is_dir() {
        println!("cargo:warning=skills padrão não baixadas; usando a cópia local existente");
        return;
    }
    let _ = std::fs::remove_dir_all(dir);
    if copiar(&origem, dir).is_err() {
        println!("cargo:warning=falha ao copiar skills padrão");
    }
    let _ = std::fs::write(dir.join(".gitkeep"), "");
    let _ = std::fs::remove_dir_all(&tmp);
}

fn copiar(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let (from, to) = (entry.path(), dst.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            copiar(&from, &to)?;
        } else if entry.file_type()?.is_file() {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}
