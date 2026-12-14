mod db;
mod forward_engineer;
mod introspect;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .manage(db::DbState::default())
        .invoke_handler(tauri::generate_handler![
            db::connect_mysql,
            db::list_databases,
            db::execute_sql,
            introspect::introspect_schema,
            forward_engineer::forward_engineer_ddl
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
