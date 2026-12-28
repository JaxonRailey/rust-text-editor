mod chat;
mod commands;
mod config;
mod context;
mod disk;
mod encoding;
mod errors;
mod files;
mod format;
mod frames;
mod git;
mod launch;
mod live;
mod mcp;
mod recovery;
mod remote;
mod search;
mod share;
mod skills;
mod telegram;
mod terminal;
mod watch;

use tauri::{Emitter, Manager};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    errors::install(&context.config().identifier);
    tauri::Builder::default()
        // First: a second start hands its files to this window and ends. Two windows
        // would overwrite each other's open tabs and unsaved drafts.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            app.state::<launch::LaunchState>()
                .push(args.into_iter().skip(1), std::path::Path::new(&cwd));
            let _ = app.emit("launch-paths", ());
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .manage(launch::LaunchState::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(chat::ChatState::default())
        .manage(mcp::McpState::default())
        .manage(live::LiveState::default())
        .manage(terminal::TerminalState::default())
        .manage(telegram::TelegramState::default())
        .manage(watch::WatchState::default())
        .setup(|app| {
            if let Ok(cwd) = std::env::current_dir() {
                let args = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned());
                app.state::<launch::LaunchState>().push(args, &cwd);
            }
            // A broken config file must not stop the editor from opening.
            let _ = telegram::restart(app.handle());
            frames::watch(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            format::format_rust,
            errors::log_error,
            watch::watch_folder,
            live::live_start,
            live::live_stop,
            live::open_page,
            files::list_dir,
            files::read_file,
            files::style_files,
            launch::take_launch_paths,
            recovery::recovery_save,
            recovery::recovery_load,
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
            search::project_files,
            search::search_files,
            search::replace_text,
            search::replace_files,
            git::git_status,
            git::git_log,
            git::git_commit_changes,
            git::git_commit_lines,
            git::git_commit_file,
            git::git_branches,
            git::git_switch,
            git::git_create_branch,
            git::git_head_file,
            git::git_commit,
            git::git_init,
            git::git_clone,
            git::git_push,
            git::git_publish,
            git::git_open_web,
            git::git_pull,
            git::git_cancel,
            git::git_fetch,
            git::git_undoable,
            git::git_undo_commit,
            git::git_stashes,
            git::git_stash,
            git::git_stash_pop,
            git::git_stash_drop,
            git::git_merge,
            git::git_revert,
            git::git_cherry_pick,
            git::git_add_remote,
            git::git_rename_branch,
            git::git_resolve,
            git::git_continue,
            git::git_abort,
            git::git_stage_lines,
            git::git_index_file,
            git::git_stage,
            git::git_unstage_paths,
            git::git_revert_lines,
            git::git_unstage_lines,
            git::git_discard,
            config::get_config,
            config::save_config,
            config::settings_path,
            config::open_config,
            commands::list_commands,
            context::folder_files,
            context::read_context,
            remote::project_file,
            chat::chat_send,
            chat::chat_cancel,
            chat::list_models,
            mcp::mcp_load,
            mcp::mcp_save,
            mcp::mcp_status,
            mcp::mcp_start,
            mcp::mcp_approve,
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
        .build(context)
        .expect("error while running tauri application")
        .run(|app, event| {
            // The MCP servers must not stay running after the editor.
            if let tauri::RunEvent::Exit = event {
                app.state::<mcp::McpState>().stop();
            }
        });
}
