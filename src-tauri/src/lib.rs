mod chat;
mod config;
mod context;
mod files;
mod format;
mod git;
mod live;
mod remote;
mod search;
mod share;
mod telegram;
mod terminal;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(chat::ChatState::default())
        .manage(live::LiveState::default())
        .manage(terminal::TerminalState::default())
        .manage(telegram::TelegramState::default())
        .setup(|app| {
            // A broken config file must not stop the editor from opening.
            let _ = telegram::restart(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            format::format_rust,
            live::live_start,
            live::live_stop,
            files::list_dir,
            files::read_file,
            files::read_image,
            files::write_file,
            files::file_mtimes,
            files::create_file,
            files::create_dir,
            files::rename_path,
            files::move_path,
            files::duplicate_file,
            files::delete_path,
            files::reveal_path,
            search::search_files,
            search::replace_text,
            search::replace_files,
            git::git_status,
            git::git_log,
            git::git_branches,
            git::git_switch,
            git::git_create_branch,
            git::git_head_file,
            git::git_commit,
            git::git_init,
            git::git_clone,
            git::git_push,
            git::git_pull,
            git::git_stage_lines,
            git::git_index_file,
            git::git_unstage,
            git::git_stage,
            git::git_unstage_paths,
            git::git_revert_lines,
            git::git_unstage_lines,
            git::git_revert_file,
            config::get_config,
            config::save_config,
            config::settings_path,
            config::open_config,
            context::folder_files,
            context::read_context,
            remote::project_file,
            chat::chat_send,
            chat::chat_cancel,
            chat::list_models,
            telegram::telegram_status,
            telegram::telegram_sync,
            telegram::telegram_connect,
            telegram::telegram_disconnect,
            telegram::telegram_set_root,
            telegram::telegram_send_text,
            telegram::telegram_send_file,
            telegram::telegram_items,
            telegram::telegram_ai_reply,
            terminal::term_spawn,
            terminal::term_write,
            terminal::term_resize,
            terminal::term_kill,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
