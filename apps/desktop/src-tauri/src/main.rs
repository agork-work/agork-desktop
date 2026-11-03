// Em release no Windows, esconde a janela de console extra. No macOS e no Linux não tem efeito.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use agork_desktop::commands;
use agork_desktop::state::AppState;

fn main() {
    let estado = match AppState::new() {
        Ok(estado) => estado,
        Err(erro) => {
            eprintln!("agork: não foi possível iniciar o banco de dados: {erro}");
            std::process::exit(1);
        }
    };

    let aplicativo = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(estado)
        .invoke_handler(tauri::generate_handler![
            commands::app_version,
            commands::load_chat_history,
            commands::save_chat_history,
            commands::open_external_url,
            commands::get_profile,
            commands::cache_editor_preferences,
            commands::list_system_fonts,
            commands::initial_setup_pending,
            commands::set_profile,
            commands::get_agent_defaults,
            commands::set_agent_defaults,
            commands::list_agents,
            commands::save_agent,
            commands::delete_agent,
            commands::clear_agork_data,
            commands::get_agent_limit,
            commands::set_agent_limit,
            commands::tool_statuses,
            commands::git_dependency_statuses,
            commands::git_auth_config,
            commands::save_git_auth_config,
            commands::pick_ssh_private_key,
            commands::github_dashboard,
            commands::git_repository_status,
            commands::git_repository_history,
            commands::git_create_branch,
            commands::git_commit_changes,
            commands::git_push,
            commands::rtk_status,
            commands::rtk_tool_statuses,
            commands::configure_rtk_tool,
            commands::billion_context_status,
            commands::install_billion_context,
            commands::list_tool_models,
            commands::list_openrouter_models,
            commands::openrouter_api_key_configured,
            commands::save_openrouter_api_key,
            commands::list_roles,
            commands::save_roles,
            commands::get_workflow_order,
            commands::set_workflow_order,
            commands::current_project,
            commands::list_projects,
            commands::remove_recent_project,
            commands::open_project,
            commands::create_project,
            commands::save_project_git_config,
            commands::save_project_appearance,
            commands::list_mcp_servers,
            commands::save_mcp_servers,
            agork_desktop::google_docs::google_docs_status,
            agork_desktop::google_docs::google_docs_set_enabled,
            agork_desktop::google_docs::google_docs_set_client_id,
            agork_desktop::google_docs::google_docs_connect,
            agork_desktop::google_docs::google_docs_disconnect,
            agork_desktop::google_docs::google_drive_create_project,
            agork_desktop::google_docs::google_docs_list,
            agork_desktop::google_docs::google_docs_read,
            commands::pick_folder,
            commands::pick_files,
            commands::save_pasted_image,
            commands::list_dir,
            commands::list_project_images,
            commands::list_chat_images,
            commands::read_project_image,
            commands::read_chat_image,
            commands::list_skills,
            commands::create_skill_draft,
            commands::import_skill_content,
            commands::install_skills_from_repo,
            commands::read_file,
            commands::write_file,
            commands::create_project_file,
            commands::delete_project_item,
            commands::transfer_project_item,
            commands::restore_files,
            commands::save_plan,
            commands::workflow_preview,
            commands::set_workflow_edges,
            commands::get_canvas_layout,
            commands::set_canvas_layout,
            commands::start_run,
            commands::decide_plan,
            commands::cancel_run,
            commands::terminal_start,
            commands::terminal_write,
            commands::terminal_resize,
            commands::terminal_stop,
            agork_desktop::editor_bridge::editor_bridge_set_consent,
            agork_desktop::editor_bridge::editor_bridge_set_settings_consent,
        ])
        .build(tauri::generate_context!());

    let aplicativo = match aplicativo {
        Ok(aplicativo) => aplicativo,
        Err(erro) => {
            eprintln!("agork: falha ao montar a aplicação: {erro}");
            std::process::exit(1);
        }
    };
    if let Err(erro) = agork_desktop::editor_bridge::start(aplicativo.handle().clone()) {
        eprintln!("agork: integração com o Editor indisponível: {erro}");
    }
    aplicativo.run(|_, _| {});
}
