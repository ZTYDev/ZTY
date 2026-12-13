#[tauri::command]
pub fn greet(name: &str) -> String {
    format!("Hello, {}! Welcome to Zest To You!", name)
}
