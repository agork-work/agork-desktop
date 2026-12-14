use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use serde::Serialize;
use serde_json::Value;

use crate::erro::ErroApp;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerMountDto {
    pub source: String,
    pub destination: String,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerContainerDto {
    pub id: String,
    pub name: String,
    pub image: String,
    pub status: String,
    pub state: String,
    pub stack: String,
    pub ports: String,
    pub networks: Vec<String>,
    pub mounts: Vec<DockerMountDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerStackDto {
    pub name: String,
    pub containers: Vec<DockerContainerDto>,
    pub networks: Vec<String>,
    pub mounts: Vec<DockerMountDto>,
    pub images: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerImageDto {
    pub id: String,
    pub repository: String,
    pub tag: String,
    pub size: String,
    pub created: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerExecResultDto {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

fn run_docker(args: &[&str]) -> Result<String, ErroApp> {
    let output = Command::new("docker").args(args).output().map_err(|e| {
        ErroApp::new(
            "docker.unavailable",
            format!("Não foi possível executar docker: {e}"),
        )
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(ErroApp::new("docker.command_failed", detail));
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn parse_labels(labels_raw: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for part in labels_raw.split(',') {
        if let Some((k, v)) = part.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

fn inspect_containers(ids: &[String]) -> BTreeMap<String, (Vec<String>, Vec<DockerMountDto>)> {
    let mut result = BTreeMap::new();
    if ids.is_empty() {
        return result;
    }

    let mut args = vec!["inspect"];
    for id in ids {
        args.push(id.as_str());
    }

    let Ok(raw) = run_docker(&args) else {
        return result;
    };

    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&raw) else {
        return result;
    };

    for item in items {
        let id = item
            .get("Id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .chars()
            .take(12)
            .collect::<String>();

        let mut networks = Vec::new();
        if let Some(nets) = item
            .get("NetworkSettings")
            .and_then(|n| n.get("Networks"))
            .and_then(|n| n.as_object())
        {
            for net_name in nets.keys() {
                networks.push(net_name.clone());
            }
        }

        let mut mounts = Vec::new();
        if let Some(mount_arr) = item.get("Mounts").and_then(|m| m.as_array()) {
            for m in mount_arr {
                let source = m
                    .get("Source")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let destination = m
                    .get("Destination")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let mode = m
                    .get("Mode")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if !destination.is_empty() {
                    mounts.push(DockerMountDto {
                        source,
                        destination,
                        mode,
                    });
                }
            }
        }

        if !id.is_empty() {
            result.insert(id, (networks, mounts));
        }
    }

    result
}

#[tauri::command]
pub fn docker_list_stacks() -> Result<Vec<DockerStackDto>, ErroApp> {
    let raw = run_docker(&["ps", "-a", "--format", "{{json .}}"])?;
    let mut containers = Vec::new();
    let mut ids = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let id = val
            .get("ID")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let name = val
            .get("Names")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let image = val
            .get("Image")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let status = val
            .get("Status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let state = val
            .get("State")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let ports = val
            .get("Ports")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let labels_raw = val.get("Labels").and_then(|v| v.as_str()).unwrap_or("");
        let labels = parse_labels(labels_raw);
        let stack = labels
            .get("com.docker.compose.project")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "standalone".to_string());

        if !id.is_empty() {
            ids.push(id.clone());
        }

        containers.push(DockerContainerDto {
            id,
            name,
            image,
            status,
            state,
            stack,
            ports,
            networks: Vec::new(),
            mounts: Vec::new(),
        });
    }

    let inspected = inspect_containers(&ids);
    for c in &mut containers {
        if let Some((nets, mounts)) = inspected.get(&c.id) {
            c.networks = nets.clone();
            c.mounts = mounts.clone();
        }
    }

    let mut grouped: BTreeMap<String, Vec<DockerContainerDto>> = BTreeMap::new();
    for c in containers {
        grouped.entry(c.stack.clone()).or_default().push(c);
    }

    let mut stacks = Vec::new();
    for (name, list) in grouped {
        let mut net_set = BTreeSet::new();
        let mut img_set = BTreeSet::new();
        let mut mounts = Vec::new();
        let mut mount_seen = BTreeSet::new();

        for c in &list {
            for n in &c.networks {
                net_set.insert(n.clone());
            }
            if !c.image.is_empty() {
                img_set.insert(c.image.clone());
            }
            for m in &c.mounts {
                let key = format!("{}:{}", m.source, m.destination);
                if mount_seen.insert(key) {
                    mounts.push(m.clone());
                }
            }
        }

        stacks.push(DockerStackDto {
            name,
            containers: list,
            networks: net_set.into_iter().collect(),
            mounts,
            images: img_set.into_iter().collect(),
        });
    }

    Ok(stacks)
}

#[tauri::command]
pub fn docker_start_container(id: String) -> Result<(), ErroApp> {
    run_docker(&["start", &id])?;
    Ok(())
}

#[tauri::command]
pub fn docker_stop_container(id: String) -> Result<(), ErroApp> {
    run_docker(&["stop", &id])?;
    Ok(())
}

#[tauri::command]
pub fn docker_remove_container(id: String) -> Result<(), ErroApp> {
    run_docker(&["rm", "-f", &id])?;
    Ok(())
}

#[tauri::command]
pub fn docker_container_logs(id: String, tail: Option<u32>) -> Result<String, ErroApp> {
    let tail_str = tail.unwrap_or(200).to_string();
    let output = Command::new("docker")
        .args(["logs", "--tail", &tail_str, &id])
        .output()
        .map_err(|e| {
            ErroApp::new(
                "docker.unavailable",
                format!("Não foi possível executar docker: {e}"),
            )
        })?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = match (stdout.is_empty(), stderr.is_empty()) {
        (false, false) => format!("{stdout}\n{stderr}"),
        (false, true) => stdout.to_string(),
        (true, false) => stderr.to_string(),
        (true, true) => String::new(),
    };

    if !output.status.success() && combined.is_empty() {
        return Err(ErroApp::new(
            "docker.command_failed",
            "Falha ao obter logs do container.",
        ));
    }
    Ok(combined)
}

#[tauri::command]
pub fn docker_stack_logs(stack: String, tail: Option<u32>) -> Result<String, ErroApp> {
    let stacks = docker_list_stacks()?;
    let Some(found) = stacks.into_iter().find(|s| s.name == stack) else {
        return Ok(String::new());
    };

    let mut out = String::new();
    for c in found.containers {
        let logs = docker_container_logs(c.id.clone(), tail).unwrap_or_default();
        if !logs.is_empty() {
            out.push_str(&format!(
                "=== {} ({}) ===\n{}\n\n",
                c.name,
                c.id,
                logs.trim_end()
            ));
        }
    }
    Ok(out)
}

#[tauri::command]
pub fn docker_exec_command(id: String, command: String) -> Result<DockerExecResultDto, ErroApp> {
    let output = Command::new("docker")
        .args(["exec", &id, "sh", "-c", &command])
        .output()
        .map_err(|e| {
            ErroApp::new(
                "docker.unavailable",
                format!("Não foi possível executar docker: {e}"),
            )
        })?;

    Ok(DockerExecResultDto {
        exit_code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).to_string(),
    })
}

#[tauri::command]
pub fn docker_list_images() -> Result<Vec<DockerImageDto>, ErroApp> {
    let raw = run_docker(&["images", "--format", "{{json .}}"])?;
    let mut images = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        images.push(DockerImageDto {
            id: val
                .get("ID")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            repository: val
                .get("Repository")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            tag: val
                .get("Tag")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            size: val
                .get("Size")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            created: val
                .get("CreatedSince")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        });
    }
    Ok(images)
}

#[tauri::command]
pub fn docker_prune_images() -> Result<String, ErroApp> {
    run_docker(&["image", "prune", "-f"])
}

#[tauri::command]
pub fn docker_pull_image(image: String) -> Result<String, ErroApp> {
    run_docker(&["pull", image.trim()])
}

#[tauri::command]
pub fn docker_inspect_network(name: String) -> Result<String, ErroApp> {
    run_docker(&["network", "inspect", name.trim()])
}
