use crate::managers::radmin::{self, MinecraftAddress, RadminStatus};

#[tauri::command]
pub async fn radmin_get_status(probe_nodes: Option<bool>) -> Result<RadminStatus, String> {
    tokio::task::spawn_blocking(move || radmin::detect_status(probe_nodes.unwrap_or(false)))
        .await
        .map_err(|error| format!("检测 Radmin 状态失败：{}", error))
}

#[tauri::command]
pub async fn radmin_launch() -> Result<String, String> {
    tokio::task::spawn_blocking(radmin::launch)
        .await
        .map_err(|error| format!("打开 Radmin VPN 失败：{}", error))?
}

#[tauri::command]
pub async fn radmin_check_minecraft(
    ip: String,
    port: u16,
) -> Result<MinecraftAddress, String> {
    Ok(radmin::check_minecraft_address(ip, port).await)
}
