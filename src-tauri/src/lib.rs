mod apps;
mod catalog;
mod components;
mod doctor;
mod downloads;
mod envvars;
mod guard;
mod jdks;
mod monitor;
mod nodevers;
mod packages;
mod residue;
mod toolinstall;
mod tools;
mod util;

use downloads::DownloadState;
use monitor::{MonitorInner, MonitorState};
use residue::ResidueState;
use std::sync::Mutex;
use toolinstall::ToolInstallState;

/// 前端能力探测：维护类高危命令（卸载 / 删除残留 / 结束进程）是否已编译进来。
/// 默认构建返回 false，前端据此禁用对应按钮；`--features maintenance` 构建返回 true。
#[tauri::command]
fn maintenance_enabled() -> bool {
    cfg!(feature = "maintenance")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 默认仅注册只读探测与「用户作用域装机配置」命令。
    // 3 个可删除用户/系统文件的维护命令（run_uninstall / delete_residue /
    // kill_process）仅在显式启用 maintenance feature 时暴露。
    #[cfg(not(feature = "maintenance"))]
    let builder = tauri::Builder::default()
        .manage(DownloadState::default())
        .manage(ToolInstallState::default())
        .manage(MonitorState(Mutex::new(MonitorInner::new())))
        .manage(ResidueState::default())
        .invoke_handler(tauri::generate_handler![
        tools::scan_toolchains,
        tools::open_tool_location,
        toolinstall::install_tool,
        toolinstall::cancel_tool_install,
        jdks::list_jdks,
        jdks::switch_jdk,
        nodevers::list_nodes,
        nodevers::switch_node,
        nodevers::list_remote_node_versions,
        nodevers::install_node_version,
        envvars::list_env_vars,
        envvars::set_env_var,
        envvars::set_path_entries,
        envvars::open_env_editor,
        downloads::start_download,
        downloads::cancel_download,
        downloads::default_download_dir,
        downloads::open_url,
        downloads::open_folder,
        downloads::reveal_in_explorer,
        downloads::resolve_editor_download,
        downloads::winget_available,
        downloads::winget_install,
        packages::package_items,
        packages::apply_package,
        packages::apply_recommended_mirrors,
        packages::config_preview,
        packages::open_config_file,
        apps::list_installed_apps,
        catalog::detect_catalog_installed,
        apps::app_dir_size,
        apps::open_app_location,
        residue::scan_residue,
        residue::registry_path_hint,
        components::system_brief,
        components::list_components,
        components::set_long_paths,
        components::set_developer_mode,
        components::open_windows_features,
        components::open_installed_updates,
        monitor::monitor_snapshot,
        residue::open_storage_path,
        doctor::run_diagnostics,
        doctor::dashboard,
        maintenance_enabled,
        ]);

    #[cfg(feature = "maintenance")]
    let builder = tauri::Builder::default()
        .manage(DownloadState::default())
        .manage(ToolInstallState::default())
        .manage(MonitorState(Mutex::new(MonitorInner::new())))
        .manage(ResidueState::default())
        .invoke_handler(tauri::generate_handler![
        tools::scan_toolchains,
        tools::open_tool_location,
        toolinstall::install_tool,
        toolinstall::cancel_tool_install,
        jdks::list_jdks,
        jdks::switch_jdk,
        nodevers::list_nodes,
        nodevers::switch_node,
        nodevers::list_remote_node_versions,
        nodevers::install_node_version,
        envvars::list_env_vars,
        envvars::set_env_var,
        envvars::set_path_entries,
        envvars::open_env_editor,
        downloads::start_download,
        downloads::cancel_download,
        downloads::default_download_dir,
        downloads::open_url,
        downloads::open_folder,
        downloads::reveal_in_explorer,
        downloads::resolve_editor_download,
        downloads::winget_available,
        downloads::winget_install,
        packages::package_items,
        packages::apply_package,
        packages::apply_recommended_mirrors,
        packages::config_preview,
        packages::open_config_file,
        apps::list_installed_apps,
        catalog::detect_catalog_installed,
        apps::run_uninstall,
        apps::app_dir_size,
        apps::open_app_location,
        residue::scan_residue,
        residue::delete_residue,
        residue::registry_path_hint,
        components::system_brief,
        components::list_components,
        components::set_long_paths,
        components::set_developer_mode,
        components::open_windows_features,
        components::open_installed_updates,
        monitor::monitor_snapshot,
        monitor::kill_process,
        residue::open_storage_path,
        doctor::run_diagnostics,
        doctor::dashboard,
        maintenance_enabled,
        ]);

    builder
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
