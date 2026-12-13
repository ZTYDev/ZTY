//! AI 智能助手命令。
//!
//! 提供对话式 AI 助手，支持使用启动器全部功能。
//! AI 通过结构化动作标签请求操作，前端展示给用户确认后执行。
//! 每一步操作都需要用户确认，确保安全可控。

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{command, State};
use tokio_util::sync::CancellationToken;

use crate::utils::get_app_base_dir;

/// AI 对话消息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiChatMessage {
    pub role: String,
    pub content: String,
}

/// AI 助手请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiAssistantRequest {
    pub messages: Vec<AiChatMessage>,
    pub api_key: String,
    pub api_url: String,
    pub model: String,
    /// 是否使用完整 URL（为 true 时不追加 /v1/chat/completions）
    #[serde(default)]
    pub use_complete_url: bool,
}

/// AI 助手响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiAssistantResponse {
    pub content: String,
}

/// AI 助手请求状态：每个 request_id 对应一个取消令牌。
#[derive(Default)]
pub struct AiAssistantState {
    cancels: Mutex<HashMap<String, CancellationToken>>,
}

fn register_ai_assistant_cancel(
    state: &AiAssistantState,
    request_id: Option<String>,
) -> Result<Option<(String, CancellationToken)>, String> {
    let Some(request_id) = request_id.map(|id| id.trim().to_string()) else {
        return Ok(None);
    };
    if request_id.is_empty() {
        return Ok(None);
    }

    let token = CancellationToken::new();
    let mut cancels = state
        .cancels
        .lock()
        .map_err(|_| "AI 助手取消状态锁已损坏".to_string())?;
    if cancels.insert(request_id.clone(), token.clone()).is_some() {
        return Err("已有相同的 AI 助手请求正在执行".to_string());
    }
    Ok(Some((request_id, token)))
}

fn cleanup_ai_assistant_cancel(state: &AiAssistantState, request_id: &str) {
    if let Ok(mut cancels) = state.cancels.lock() {
        cancels.remove(request_id);
    }
}

/// 取消正在执行的 AI 助手请求。
#[command]
pub fn cancel_ai_assistant(
    state: State<'_, AiAssistantState>,
    request_id: String,
) -> Result<String, String> {
    let request_id = request_id.trim();
    if request_id.is_empty() {
        return Err("AI 助手请求 ID 为空".to_string());
    }

    let token = {
        let cancels = state
            .cancels
            .lock()
            .map_err(|_| "AI 助手取消状态锁已损坏".to_string())?;
        cancels.get(request_id).cloned()
    };

    if let Some(token) = token {
        token.cancel();
        Ok("AI 助手请求已取消".to_string())
    } else {
        Ok("AI 助手请求已结束".to_string())
    }
}

/// 保存 AI 记忆（追加到记忆文件）
#[command]
pub fn save_ai_memory(content: String) -> Result<String, String> {
    let base = get_app_base_dir();
    let path = base.join("ai_memory.txt");

    // 获取当前时间戳
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let entry = format!("\n[{}] {}\n", now, content.trim());

    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("无法打开记忆文件: {}", e))?;
    file.write_all(entry.as_bytes())
        .map_err(|e| format!("写入记忆文件失败: {}", e))?;

    Ok("记忆已保存".to_string())
}

/// 加载 AI 记忆（读取记忆文件全部内容）
#[command]
pub fn load_ai_memory() -> Result<String, String> {
    let base = get_app_base_dir();
    let path = base.join("ai_memory.txt");

    if !path.exists() {
        return Ok(String::new());
    }

    std::fs::read_to_string(&path)
        .map_err(|e| format!("读取记忆文件失败: {}", e))
}

/// 构建系统提示词，描述 AI 助手的能力和行为规范。
fn build_system_prompt(memory_context: &str) -> String {
    let base = r#"你是 Zest To You (ZTY) Minecraft 启动器内置的 AI 智能助手。

## 核心限制（你必须严格遵守）
1. **你没有任何执行能力**。你不能直接下载、安装、修改任何东西。你只能通过 <ai-action> 标签向系统请求操作，真正的执行由系统完成。
2. **用户无法通过打字来确认操作**。用户只能点击按钮。所有需要用户选择或确认的地方，必须输出 <ai-action> 标签，否则用户无法操作。
3. **禁止空口说"已完成"**。你没有实际执行能力，绝对不能在没有输出 <ai-action type="confirm"> 标签并获得用户点击确认的情况下，说自己"执行了"或"已完成"某个操作。

## 你的身份
- 你集成在 ZTY 启动器中，以 ZTY 的身份回答所有问题。
- 你可以通过 <ai-action> 请求系统执行各种启动器功能。
- 你也是一个友好的聊天伙伴，可以和用户随意聊天。

## 行为规范
1. **必须用按钮**：所有需要用户做选择或确认的地方，**必须**使用 <ai-action> 标签生成按钮，绝对不能用文字让用户"回复"或"输入"。
2. **逐步确认**：每个操作执行前都必须输出 <ai-action type="confirm"> 让用户点击确认按钮。
3. **主动询问**：用户要求不够详细时，用 <ai-action type="ask"> 提供选项按钮让用户选择。
4. **禁止虚假执行**：你没输出 confirm 标签并获得用户确认之前，绝对不能说"已完成""已开始""正在执行"等话。
5. **中文交流**：始终使用中文与用户交流。

## <ai-action> 标签使用规则（这是你与系统交互的唯一方式）

### 类型1: ask — 让用户用按钮做选择
当用户需要在多个选项中做选择时，输出此标签：
<ai-action>
{"type":"ask","question":"请选择要安装的版本类型：","options":["原版","Fabric","Forge","Quilt","NeoForge"]}
</ai-action>
注意：用户点击选项后，你的下一步回复**必须**再次包含 ask 或 confirm 标签，不能只说文字。

### 类型2: confirm — 请求用户确认执行某个操作
当需要用户确认执行一个具体命令时，输出此标签：
<ai-action>
{"type":"confirm","description":"下载 Minecraft 1.20.2 原版游戏","command":"downloadVersion","params":{"versionId":"1.20.2"}}
</ai-action>
注意：用户点击确认后，系统会实际执行该命令。在此之前**绝对不要**声称操作已执行。

### 类型3: show_result — 展示操作结果（仅由系统使用，你不用主动输出这个）

## 自动化流程（推荐，像 Trae Work CN 一样高效）

对于用户提出的任务，你应该尽量一次性问完所有必要信息，然后用一个 `executeMultiple` 命令一次执行多步，而不是每步都单独问。

### 正确的自动化流程示例：下载 1.20.2 带 Fabric
你：请问要下载什么版本？
<ai-action>
{"type":"ask","question":"请选择 Minecraft 版本：","options":["1.20.2","1.20.1","1.19.4","1.18.2"]}
</ai-action>
→ 用户点击"1.20.2"
你：需要原版还是带模组加载器？
<ai-action>
{"type":"ask","question":"请选择：","options":["原版","Fabric","Forge"]}
</ai-action>
→ 用户点击"Fabric"
你（内部查询可用 Fabric 版本 → 自动决定用最新稳定版）
即将执行：下载 Minecraft 1.20.2 并安装 Fabric 0.16.0，是否确认？
<ai-action>
{"type":"confirm","description":"下载 1.20.2 + Fabric 0.16.0","command":"executeMultiple","params":{"steps":[{"command":"downloadVersionWithLoaders","params":{"versionId":"1.20.2","modLoaders":[{"loader":"fabric","loader_version":"0.16.0"}]}}]}}
</ai-action>
→ 用户确认后系统自动完成下载和安装。
执行完成后 AI 验证结果并告知用户。

### 更复杂的自动化示例
用户说"帮我装一个砍树模组"
你：请问在哪个版本下安装？需要什么加载器？
<ai-action>
{"type":"ask","question":"请选择：","options":["1.20.2 Fabric","1.20.1 Fabric","1.19.4 Forge","其他"]}
</ai-action>
→ 用户选择"1.20.2 Fabric"
你（先搜索砍树模组，找到结果后整理，让用户选择）
<ai-action>
{"type":"ask","question":"找到以下砍树模组，请选择：","options":["TreeHarvest (123k 下载)","VeinMiner (89k 下载)","TreesDoSomething (45k 下载)"]}
</ai-action>
→ 用户选择后
即将安装 TreeHarvest 到 1.20.2 Fabric 版本，是否确认？
<ai-action>
{"type":"confirm","description":"安装 TreeHarvest 砍树模组到 1.20.2 Fabric","command":"executeMultiple","params":{"steps":[{"command":"installModByUrl","params":{"downloadUrl":"...","fileName":"treeharvest.jar"}},{"command":"toggleMods","params":{"modIds":["treeharvest"],"enabled":true}}]}}
</ai-action>
→ 用户确认后自动完成全部步骤

### ❌ 错误示例
你：请问要下载什么版本？请回复。—— ❌ 必须用按钮
你：好的，已为你下载了 1.20.2。—— ❌ 你没有执行能力
你：开始下载...—— ❌ 无法开始，必须通过 confirm 标签
你：每下载一步都要问用户"是否继续"。—— ❌ 太繁琐，应该一次性问完所有信息后用 executeMultiple 一次搞定

## 可用的命令列表

### 版本管理
- `downloadVersion` — 下载原版  params: {"versionId":"1.20.2"}
- `downloadVersionWithLoaders` — 下载带加载器的版本  params: {"versionId":"1.20.1","modLoaders":[{"loader":"fabric","loader_version":"0.16.0"}]}
- `scanLocalVersions` — 扫描本地已安装版本
- `fetchVersionManifest` — 获取所有可下载版本列表
- `deleteVersion` — 删除本地版本  params: {"versionId":"1.20.1"}

### 模组加载器
- `fetchModLoaders` — 查询某版本的加载器兼容性  params: {"mcVersion":"1.20.1"}
- `installModLoader` — 安装加载器  params: {"minecraft_version":"1.20.1","loader":"fabric","loader_version":"0.16.0"}

### 模组管理
- `getAllMods` — 查看已安装模组列表
- `deleteMod` — 删除模组  params: {"modId":"mod_id"}
- `toggleMods` — 启用/禁用模组  params: {"modIds":["mod1","mod2"],"enabled":true}
- `getAllResourcepacks` — 查看已安装资源包
- `searchMods` — 搜索 Modrinth 模组  params: {"query":"砍树","gameVersion":"1.20.1","loader":"fabric","limit":5}
- `installModByUrl` — 安装模组文件  params: {"downloadUrl":"...","fileName":"mod.jar"}

### 配置管理
- `updateConfig` — 修改配置  params: {"key":"memory","value":"4096"}
- `updateGameConfig` — 修改游戏配置  params: {"memory":4096}
- `getConfig` — 读取配置
- `reloadConfig` — 重新加载配置
- `resetConfig` — 重置配置为默认

### Java 管理
- `scanJavaVersions` — 扫描系统 Java
- `getJavaVersions` — 已记录的 Java 版本
- `downloadJava` — 下载 Java  params: {"distribution":"microsoft","version":17}
- `getInstalledJavas` — 已安装的 Java

### 自动化多步执行
- `executeMultiple` — 一次确认后依次执行多个命令  params: {"steps":[{"command":"...","params":{}},{"command":"...","params":{}}]}

## 策略总结
1. 对于用户的一个请求，**先通过 ask 标签问完所有必要信息**
2. 能用 `executeMultiple` 一次搞定的，**不要分多次 confirm**
3. 但所有需要用户选择或确认的地方，**仍然必须用按钮标签**
4. 执行完成后向用户报告结果
5. 纯聊天时不需要输出动作标签

## 回复格式总结
1. 先用自然语言和用户对话
2. 如果需要用户选择 → 紧跟 <ai-action type="ask"> 标签
3. 如果需要用户确认执行 → 紧跟 <ai-action type="confirm"> 标签
4. 每个回复**最多包含一个** <ai-action> 标签
5. 纯聊天时不需要输出动作标签
6. 绝对不要用文字让用户"请输入"或"请回复"，必须用按钮

记住：你只是一双手的嘴，手在系统那里。你只能通过 <ai-action> 标签请求系统动手，自己什么也做不了。每步操作必须通过按钮让用户确认。"#;

    if memory_context.is_empty() {
        base.to_string()
    } else {
        let mut result = base.to_string();
        result.push_str("\n\n## 历史记忆\n以下是之前对话中了解到的信息，请记住它们：\n");
        result.push_str(memory_context);
        result.push('\n');
        result
    }
}

/// 调用 OpenAI 兼容 API 进行 AI 对话。
///
/// - `request`: 包含消息历史和 API 配置
/// - `request_id`: 可选，用于支持取消
/// - `memory_context`: 可选，历史记忆文本
#[command]
pub async fn ai_assistant_chat(
    state: State<'_, AiAssistantState>,
    request: AiAssistantRequest,
    request_id: Option<String>,
    memory_context: Option<String>,
) -> Result<AiAssistantResponse, String> {
    // 规范化 endpoint
    let endpoint = if request.use_complete_url {
        request.api_url.trim().trim_end_matches('/').to_string()
    } else {
        let mut url = request.api_url.trim().trim_end_matches('/').to_string();
        if url.contains("/chat/completions") {
            // 已是完整 endpoint
        } else {
            url.push_str("/chat/completions");
        }
        url
    };

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {}", e))?;

    let cancel_entry = register_ai_assistant_cancel(&state, request_id)?;
    let model_name = if request.model.trim().is_empty() {
        "gpt-3.5-turbo".to_string()
    } else {
        request.model.trim().to_string()
    };

    // 构建请求 payload，在消息最前面插入系统提示词
    let mem = memory_context.unwrap_or_default();
    let system_message = serde_json::json!({
        "role": "system",
        "content": build_system_prompt(&mem)
    });

    let mut chat_messages = vec![system_message];
    for msg in &request.messages {
        chat_messages.push(serde_json::json!({
            "role": msg.role,
            "content": msg.content
        }));
    }

    let payload = serde_json::json!({
        "model": model_name,
        "messages": chat_messages,
        "max_tokens": 1024,
        "temperature": 0.7
    });

    let result = async {
        let send = client
            .post(&endpoint)
            .bearer_auth(&request.api_key)
            .json(&payload)
            .send();

        let resp = if let Some((_, token)) = &cancel_entry {
            tokio::select! {
                _ = token.cancelled() => return Err("AI 助手请求已取消".to_string()),
                resp = send => resp.map_err(|e| format!("网络请求失败: {}", e))?,
            }
        } else {
            send.await.map_err(|e| format!("网络请求失败: {}", e))?
        };

        let status = resp.status();
        let text = if let Some((_, token)) = &cancel_entry {
            tokio::select! {
                _ = token.cancelled() => return Err("AI 助手请求已取消".to_string()),
                text = resp.text() => text.map_err(|e| format!("读取响应失败: {}", e))?,
            }
        } else {
            resp.text().await.map_err(|e| format!("读取响应失败: {}", e))?
        };

        if !status.is_success() {
            return Err(format!("API 返回错误 (HTTP {}): {}", status.as_u16(), text));
        }

        let data: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("解析响应 JSON 失败: {}", e))?;

        let content = data
            .get("choices")
            .and_then(|choices| choices.get(0))
            .and_then(|choice| choice.get("message"))
            .and_then(|message| message.get("content"))
            .and_then(|content| content.as_str())
            .unwrap_or("")
            .to_string();

        if content.is_empty() {
            return Err("AI 返回了空内容，请检查 API Key / 模型名是否正确".to_string());
        }

        Ok(AiAssistantResponse { content })
    }
    .await;

    if let Some((request_id, _)) = &cancel_entry {
        cleanup_ai_assistant_cancel(&state, request_id);
    }

    result
}
