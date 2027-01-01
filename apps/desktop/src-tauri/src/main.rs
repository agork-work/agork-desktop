// Em release no Windows, esconde a janela de console extra. No macOS e no Linux não tem efeito.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use agork_desktop::commands;
use agork_desktop::state::AppState;
use tauri::Manager;

#[cfg(target_os = "macos")]
fn configurar_barra_titulo_macos(app: &tauri::App) {
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSToolbar, NSWindow, NSWindowToolbarStyle};
    use objc2_foundation::NSString;

    let Some(janela) = app.get_webview_window("main") else {
        return;
    };
    let Ok(ns_window_ptr) = janela.ns_window() else {
        return;
    };
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };

    // SAFETY: `ns_window()` retorna o ponteiro válido da NSWindow principal na main thread.
    unsafe {
        let ns_window = &*(ns_window_ptr as *const NSWindow);
        let id = NSString::from_str("agork.unified.toolbar");
        let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &id);
        ns_window.setToolbar(Some(&toolbar));
        ns_window.setToolbarStyle(NSWindowToolbarStyle::Unified);
    }
}

#[cfg(target_os = "linux")]
fn configurar_janela_linux(app: &tauri::App) {
    if let Some(janela) = app.get_webview_window("main") {
        let _ = janela.set_decorations(false);
        if let Some(icone) = app.default_window_icon().cloned() {
            let _ = janela.set_icon(icone);
        }
    }
}

fn proteger_banco(
    comandos: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    move |invoke| {
        let state = invoke.message.webview_ref().state::<AppState>();
        if invoke.message.command() != "get_store_warning" {
            if let Err(erro) = state.ensure_writable_store() {
                invoke.resolver.reject(erro);
                return true;
            }
        }
        comandos(invoke)
    }
}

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
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            configurar_barra_titulo_macos(app);
            #[cfg(target_os = "linux")]
            configurar_janela_linux(app);
            if app.state::<AppState>().aviso_banco.is_none() {
                agork_desktop::cloud::sincronizar_ao_abrir(app.handle().clone());
            }
            let _ = app;
            Ok(())
        })
        .manage(estado)
        .invoke_handler(proteger_banco(tauri::generate_handler![
            commands::load_chat_history,
            commands::save_chat_history,
            commands::open_external_url,
            agork_desktop::jira::jira_connected,
            agork_desktop::jira::jira_connect,
            agork_desktop::jira::jira_cancel_connect,
            agork_desktop::jira::jira_disconnect,
            agork_desktop::jira::jira_tickets,
            commands::open_local_path,
            commands::get_profile,
            commands::cache_editor_preferences,
            commands::list_system_fonts,
            commands::initial_setup_pending,
            commands::set_profile,
            commands::get_agent_defaults,
            commands::set_agent_defaults,
            commands::list_agents,
            commands::get_agent_agy_permissions,
            commands::set_agent_agy_permissions,
            commands::save_agent,
            commands::apply_agent_realignment,
            commands::delete_agent,
            commands::clear_agork_data,
            commands::get_agent_limit,
            commands::set_agent_limit,
            commands::tool_statuses,
            commands::get_openai_compatible_config,
            commands::set_openai_compatible_config,
            commands::list_openai_compatible_models,
            commands::git_dependency_statuses,
            commands::git_auth_config,
            commands::save_git_auth_config,
            commands::pick_ssh_private_key,
            agork_desktop::github::github_app_status,
            agork_desktop::github::gh_list_accounts,
            agork_desktop::github::gh_get_project_account,
            agork_desktop::github::gh_set_project_account,
            agork_desktop::github::github_app_save_token,
            agork_desktop::github::github_app_start_device_flow,
            agork_desktop::github::github_app_poll_device_flow,
            agork_desktop::github::github_app_disconnect,
            agork_desktop::github::github_list_subrepos,
            agork_desktop::github::github_resolved_issues_count,
            agork_desktop::github::github_repos_status,
            agork_desktop::github::github_app_dashboard,
            agork_desktop::github::github_pull_request,
            agork_desktop::github::github_pull_request_checks,
            agork_desktop::github::github_pull_check_log,
            agork_desktop::github::github_project_pull_hosts,
            agork_desktop::github::github_list_owners,
            agork_desktop::github::github_list_owner_repos,
            agork_desktop::data_management::backup_agork_settings,
            agork_desktop::data_management::restore_agork_settings,
            agork_desktop::data_management::clear_agork_module,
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
            agork_desktop::project_setup::inspect_project_setup,
            commands::create_project,
            commands::save_project_git_config,
            commands::save_project_appearance,
            commands::save_project_settings,
            commands::save_project_agent_selection,
            commands::get_project_agent_selection,
            commands::get_work_profiles,
            commands::save_work_profiles,
            commands::get_project_work_profile,
            commands::save_project_work_profile,
            agork_desktop::project_setup::default_projects_dir,
            agork_desktop::project_setup::save_project_setup,
            agork_desktop::project_setup::cancel_project_setup,
            commands::load_project_messages,
            commands::save_project_messages,
            commands::list_mcp_servers,
            commands::save_mcp_servers,
            commands::pick_folder,
            commands::pick_files,
            commands::save_pasted_image,
            commands::list_dir,
            commands::list_chat_images,
            commands::read_project_image,
            commands::read_chat_image,
            commands::list_skills,
            commands::list_default_skills,
            commands::sync_default_skills,
            commands::create_skill_draft,
            commands::import_skill_content,
            commands::install_skills_from_repo,
            commands::delete_skill,
            agork_desktop::skills_marketplace::list_marketplace_skills,
            agork_desktop::skills_marketplace::install_marketplace_skill,
            agork_desktop::skills_security::scan_installed_skills,
            commands::read_file,
            commands::write_file,
            commands::restore_files,
            commands::save_plan,
            commands::list_workflows,
            commands::create_workflow,
            commands::set_active_workflow,
            commands::delete_workflow,
            commands::add_workflow_node,
            commands::remove_workflow_node,
            commands::update_workflow_node,
            commands::list_workflow_runs,
            commands::workflow_preview,
            commands::set_workflow_edges,
            commands::get_canvas_layout,
            commands::set_canvas_layout,
            commands::start_run,
            commands::decide_plan,
            commands::answer_sudo_request,
            commands::cancel_run,
            commands::cancel_subagent,
            commands::orchestrator_get_state,
            commands::orchestrator_enqueue,
            commands::orchestrator_dequeue,
            commands::orchestrator_remove_queued,
            commands::orchestrator_set_step_plan,
            commands::orchestrator_resolve_delegation,
            agork_desktop::os_notify::send_os_notification,
            agork_desktop::local_sessions::list_local_cli_sessions,
            agork_desktop::local_sessions::import_local_cli_session,
            agork_desktop::quality_fix::stop_quality_fixes,
            agork_desktop::quality_fix::stop_quality_fix,
            agork_desktop::quality_fix::wait_quality_delivery,
            agork_desktop::quality_fix::get_quality_fix_cycle,
            agork_desktop::quality_fix::get_quality_fix_files,
            agork_desktop::quality_fix::accept_quality_fix,
            agork_desktop::quality_fix::accept_quality_gate,
            agork_desktop::quality_fix::continue_quality_fix,
            agork_desktop::quality_gate::get_quality_preferences,
            agork_desktop::quality_gate::set_quality_preferences,
            agork_desktop::quality_gate::quality_gate_repositories,
            agork_desktop::quality_gate::preview_quality_gate,
            agork_desktop::quality_gate::plan_pr_quality,
            agork_desktop::quality_rules::quality_rules_editor,
            agork_desktop::quality_rules::save_quality_rules,
            agork_desktop::quality_gate::start_quality_gate,
            agork_desktop::quality_gate::cancel_quality_gate,
            agork_desktop::quality_gate::get_quality_gate,
            agork_desktop::quality_gate::refresh_quality_gate,
            agork_desktop::quality_gate::read_quality_gate_file,
            agork_desktop::quality_gate::invalidate_unfingerprinted_quality_gates,
            agork_desktop::quality_gate::list_quality_gates,
            agork_desktop::quality_gate::quality_gate_overview,
            agork_desktop::quality_gate::quality_gate_report,
            agork_desktop::dev_harness::detect_project_dev_checks,
            agork_desktop::dev_harness::run_project_dev_checks,
            agork_desktop::dev_harness::cancel_project_dev_checks,
            agork_desktop::dev_harness::list_task_worktrees,
            agork_desktop::dev_harness::create_task_worktree,
            agork_desktop::dev_harness::remove_task_worktree,
            agork_desktop::dev_harness::task_worktree_removal_preview,
            agork_desktop::dev_harness::task_worktree_diff_summary,
            agork_desktop::dev_harness::get_project_dev_server_status,
            agork_desktop::dev_harness::start_project_dev_server,
            agork_desktop::dev_harness::stop_project_dev_server,
            commands::terminal_start,
            commands::terminal_write,
            commands::terminal_resize,
            commands::terminal_stop,
            agork_desktop::state::get_store_warning,
            agork_desktop::cloud::cloud_status,
            agork_desktop::cloud::cloud_start_login,
            agork_desktop::cloud::cloud_poll_login,
            agork_desktop::cloud::cloud_disconnect,
            agork_desktop::cloud::cloud_sync_skills,
            agork_desktop::cloud::cloud_gateway_provider,
            agork_desktop::cloud::cloud_report_usage,
            agork_desktop::messages_db::db_upsert_conversation,
            agork_desktop::messages_db::db_apply_conversation,
            agork_desktop::messages_db::db_history_migrated,
            agork_desktop::messages_db::db_list_conversations,
            agork_desktop::messages_db::db_delete_conversation,
            agork_desktop::messages_db::db_upsert_message,
            agork_desktop::messages_db::db_list_messages_page,
            agork_desktop::messages_db::db_save_message_diff,
            agork_desktop::messages_db::db_store_file_diff,
            agork_desktop::messages_db::db_load_file_diff,
            agork_desktop::messages_db::db_list_message_diffs_meta,
            agork_desktop::messages_db::db_get_message_diff,
            agork_desktop::vault_env::vault_status,
            agork_desktop::vault_env::vault_init,
            agork_desktop::vault_env::vault_unlock,
            agork_desktop::vault_env::vault_lock,
            agork_desktop::vault_env::vault_list_keys,
            agork_desktop::vault_env::vault_set_secret,
            agork_desktop::vault_env::vault_delete_secret,
            agork_desktop::vault_env::get_project_environments,
            agork_desktop::vault_env::save_project_environments,
            agork_desktop::vault_env::set_active_environment,
            agork_desktop::vault_env::test_mcp_server,
            agork_desktop::aws_sso::aws_list_profiles,
            agork_desktop::aws_sso::aws_sso_status,
            agork_desktop::aws_sso::aws_sso_login,
            agork_desktop::aws_sso::cloud_sso_status,
            agork_desktop::aws_sso::cloud_sso_login,
            agork_desktop::aws_sso::aws_eks_update_kubeconfig,
            agork_desktop::aws_sso::aws_eks_detect_and_configure,
            agork_desktop::aws_sso::do_list_contexts,
            agork_desktop::aws_sso::kube_list_contexts,
        ]))
        .build(tauri::generate_context!());

    let aplicativo = match aplicativo {
        Ok(aplicativo) => aplicativo,
        Err(erro) => {
            eprintln!("agork: falha ao montar a aplicação: {erro}");
            std::process::exit(1);
        }
    };
    aplicativo.run(|_, event| {
        if matches!(
            event,
            tauri::RunEvent::Exit | tauri::RunEvent::ExitRequested { .. }
        ) {
            agork_desktop::quality_gate::cancel_all_quality_gates();
            agork_desktop::dev_harness::stop_all_dev_servers();
        }
    });
}
