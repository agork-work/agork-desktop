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
            commands::get_profile,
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
            commands::rtk_status,
            commands::list_tool_models,
            commands::list_roles,
            commands::save_roles,
            commands::get_workflow_order,
            commands::set_workflow_order,
            commands::current_project,
            commands::list_projects,
            commands::remove_recent_project,
            commands::open_project,
            commands::create_project,
            commands::pick_folder,
            commands::pick_files,
            commands::list_dir,
            commands::list_project_images,
            commands::read_project_image,
            commands::read_chat_image,
            commands::list_skills,
            commands::create_skill_draft,
            commands::import_skill_content,
            commands::install_skills_from_repo,
            commands::read_file,
            commands::write_file,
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
        ])
        .build(tauri::generate_context!());

    let aplicativo = match aplicativo {
        Ok(aplicativo) => aplicativo,
        Err(erro) => {
            eprintln!("agork: falha ao montar a aplicação: {erro}");
            std::process::exit(1);
        }
    };
    aplicativo.run(|_, _| {});
}
