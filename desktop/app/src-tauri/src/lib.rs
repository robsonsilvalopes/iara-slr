//! AI LitReview Desktop: janela Tauri e comandos.

mod appraisal;
mod commands;
mod error;
mod markdown;
mod models;
mod open_access;
mod planning;
mod report;
mod screening;
mod search;
mod state;
mod studies;
mod sync;
mod tasks;

use alr_config::{ConfigStore, KeyringStore, ModelsStore};
use directories::ProjectDirs;
use tauri::{Manager, RunEvent};
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

use crate::state::{AppState, Paths};

pub fn run() {
    let paths = match app_paths() {
        Some(p) => p,
        None => {
            eprintln!("não foi possível determinar a pasta de configuração do usuário");
            std::process::exit(1);
        }
    };
    // O guard mantém o log em arquivo gravando até o fim do processo.
    let _log_guard = init_logging(&paths);
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        "AI LitReview iniciando"
    );

    let config = match ConfigStore::load(&paths.config_dir) {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "não foi possível carregar as configurações");
            eprintln!("não foi possível carregar as configurações: {e}");
            std::process::exit(1);
        }
    };
    let models = match ModelsStore::load(&paths.config_dir) {
        Ok(m) => m,
        Err(e) => {
            tracing::error!(error = %e, "não foi possível carregar os modelos de IA");
            eprintln!("não foi possível carregar os modelos de IA: {e}");
            std::process::exit(1);
        }
    };
    let state = AppState::new(paths, config, models, Box::new(KeyringStore));

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(state)
        .setup(|app| {
            let _ = app.state::<AppState>().handle.set(app.handle().clone());
            markdown::spawn(app.handle().clone());
            sync::spawn_auto(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::get_settings,
            commands::save_settings,
            commands::set_secret,
            commands::delete_secret,
            commands::list_recent,
            commands::forget_recent,
            commands::create_project,
            commands::open_project,
            commands::close_project,
            commands::current_project,
            commands::update_project_info,
            search::search_database,
            search::import_search_results,
            planning::list_numbered,
            planning::save_numbered,
            planning::delete_numbered,
            planning::list_search_strings,
            planning::save_search_string,
            planning::delete_search_string,
            planning::template_types,
            planning::list_templates,
            planning::save_template,
            planning::delete_template,
            planning::copyable_templates,
            planning::copy_template,
            planning::framework_definitions,
            planning::get_framework,
            planning::save_framework,
            planning::refresh_project,
            planning::export_default_path,
            planning::export_planning,
            planning::import_preview,
            planning::import_planning,
            planning::create_project_from_export,
            studies::study_page,
            studies::study_uuids,
            studies::study_databases,
            studies::get_study,
            studies::save_study,
            studies::delete_study,
            studies::preview_study_file,
            studies::import_study_file,
            studies::attach_study_pdf,
            studies::remove_study_pdf,
            studies::open_study_pdf,
            studies::attach_pdfs_by_name,
            studies::set_duplicates_decision,
            studies::auto_remove_duplicates,
            studies::include_unclassified,
            studies::duplicate_matches,
            studies::included_export_path,
            studies::export_included_studies,
            markdown::markdown_status,
            markdown::study_markdown,
            markdown::regenerate_markdown,
            markdown::retry_markdown_failures,
            models::openrouter_catalog,
            models::ollama_models,
            models::available_models,
            models::add_available_model,
            models::remove_available_model,
            models::test_model,
            tasks::task_groups,
            tasks::cancel_task_group,
            tasks::retry_task_group,
            screening::list_screenings,
            screening::add_screening,
            screening::update_screening_date,
            screening::delete_screening,
            screening::process_screening,
            screening::set_screening_decision,
            screening::study_screenings,
            screening::screening_studies,
            screening::compare_screenings,
            screening::get_initial_study,
            screening::set_initial_decision,
            screening::include_initial_na,
            screening::calibration_state,
            screening::draw_calibration,
            screening::enlarge_calibration,
            screening::delete_calibration,
            screening::save_calibration_settings,
            screening::apply_calibration,
            screening::consolidate_calibration,
            screening::screening_export_path,
            screening::export_screening_xlsx,
            screening::export_initial_included,
            screening::export_screening_file,
            screening::import_screening_file,
            screening::get_final_study,
            screening::set_final_decision,
            screening::export_final_included,
            open_access::open_access_status,
            open_access::start_open_access_search,
            open_access::cancel_open_access_search,
            open_access::study_pdf_bytes,
            appraisal::list_extraction_fields,
            appraisal::add_extraction_field,
            appraisal::update_extraction_field,
            appraisal::delete_extraction_field,
            appraisal::list_quality_questions,
            appraisal::add_quality_question,
            appraisal::update_quality_question,
            appraisal::delete_quality_question,
            appraisal::list_runs,
            appraisal::get_run,
            appraisal::add_run,
            appraisal::delete_run,
            appraisal::process_run,
            appraisal::run_studies,
            appraisal::get_extraction_study,
            appraisal::save_extraction_values,
            appraisal::get_quality_study,
            appraisal::save_quality_scores,
            appraisal::run_export_path,
            appraisal::export_run,
            report::project_report,
            report::prisma_view,
            report::save_prisma_flow,
            report::save_prisma_checklist,
            report::report_export_path,
            report::export_prisma_svg,
            report::export_prisma_checklist,
            report::write_export_file,
            sync::list_servers,
            sync::add_server,
            sync::remove_server,
            sync::save_sync_defaults,
            sync::test_server,
            sync::connect_server,
            sync::cancel_connect,
            sync::disconnect_server,
            sync::remote_projects,
            sync::clone_remote_project,
            sync::sync_status,
            sync::link_project,
            sync::sync_now,
            sync::set_sync_preferences,
            sync::unlink_project,
            sync::sync_conflicts,
            sync::resolve_sync_conflict,
            sync::sync_history,
        ])
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(e) => {
            tracing::error!(error = %e, "falha ao iniciar a janela");
            std::process::exit(1);
        }
    };

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            // Fecha o banco com checkpoint do WAL antes de sair.
            let state = handle.state::<AppState>();
            tauri::async_runtime::block_on(async {
                sync::sync_before_close(&state).await;
                state.close_project().await;
            });
            tracing::info!("AI LitReview encerrado");
        }
    });
}

/// Windows: `%APPDATA%\AILitReview\config`, `%LOCALAPPDATA%\AILitReview\data\logs` e
/// `%LOCALAPPDATA%\AILitReview\cache`.
/// Linux: `~/.config/ailitreview`, `~/.local/share/ailitreview/logs` e `~/.cache/ailitreview`.
fn app_paths() -> Option<Paths> {
    let dirs = ProjectDirs::from("", "", "AILitReview")?;
    Some(Paths {
        config_dir: dirs.config_dir().to_path_buf(),
        log_dir: dirs.data_local_dir().join("logs"),
        cache_dir: dirs.cache_dir().to_path_buf(),
    })
}

fn init_logging(paths: &Paths) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let filter = EnvFilter::try_from_env("ALR_LOG").unwrap_or_else(|_| EnvFilter::new("info"));

    let file_layer = std::fs::create_dir_all(&paths.log_dir).ok().and_then(|()| {
        tracing_appender::rolling::Builder::new()
            .rotation(tracing_appender::rolling::Rotation::DAILY)
            .filename_prefix("ailitreview")
            .filename_suffix("log")
            .max_log_files(14)
            .build(&paths.log_dir)
            .ok()
    });

    match file_layer {
        Some(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            tracing_subscriber::registry()
                .with(filter)
                .with(fmt::layer().with_writer(std::io::stderr))
                .with(fmt::layer().with_ansi(false).with_writer(writer))
                .init();
            Some(guard)
        }
        None => {
            tracing_subscriber::registry()
                .with(filter)
                .with(fmt::layer().with_writer(std::io::stderr))
                .init();
            None
        }
    }
}
