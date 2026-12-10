use tauri::ipc::Channel;
use tauri::{AppHandle, State};

use crate::db::SharedDbManager;
use crate::types::*;

#[tauri::command]
pub async fn ai_assist_stream(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    on_event: Channel<AiStreamEvent>,
    request: AiRequest,
) -> Result<(), String> {
    crate::ai::ai_assist_stream(app, db, on_event, request).await
}

#[tauri::command]
pub async fn ai_quick_fix(
    app: AppHandle,
    request: AiQuickFixRequest,
) -> Result<AiQuickFixResponse, String> {
    crate::ai::ai_quick_fix(app, request).await
}

#[tauri::command]
pub async fn ai_explain_plan(
    app: AppHandle,
    request: AiExplainPlanRequest,
) -> Result<AiExplainPlanResponse, String> {
    crate::ai::ai_explain_plan(app, request).await
}

#[tauri::command]
pub async fn ai_tab_name(app: AppHandle, request: AiTabNameRequest) -> Result<String, String> {
    crate::ai::ai_tab_name(app, request).await
}

#[tauri::command]
pub async fn ai_chat_title(app: AppHandle, request: AiChatTitleRequest) -> Result<String, String> {
    crate::ai::ai_chat_title(app, request).await
}

#[tauri::command]
pub async fn ai_generate_sql(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    request: AiGenerateSqlRequest,
) -> Result<AiGenerateSqlResponse, String> {
    crate::ai::ai_generate_sql(app, db, request).await
}

#[tauri::command]
pub async fn ai_inline_edit(
    app: AppHandle,
    request: AiInlineEditRequest,
) -> Result<String, String> {
    crate::ai::ai_inline_edit(app, request).await
}

#[tauri::command]
pub async fn ai_resolve_filter(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    request: AiFilterRequest,
) -> Result<AiFilterResponse, String> {
    crate::ai::ai_resolve_filter(app, db, request).await
}

#[tauri::command]
pub async fn ai_complete_sql(
    app: AppHandle,
    request: AiCompleteSqlRequest,
) -> Result<String, String> {
    crate::ai::ai_complete_sql(app, request).await
}

#[tauri::command]
pub async fn ai_troubleshoot_connection(
    app: AppHandle,
    error: String,
    details: String,
    provider: String,
    api_key: String,
    model: Option<String>,
    base_url: Option<String>,
) -> Result<String, String> {
    crate::ai::ai_troubleshoot_connection(app, error, details, provider, api_key, model, base_url)
        .await
}

// ─── AI provider status ───

#[tauri::command]
pub async fn provider_status(
    ai: State<'_, crate::ai::Ai>,
    provider: String,
    api_key: Option<String>,
    base_url: Option<String>,
) -> Result<crate::ai::ProviderStatus, String> {
    Ok(crate::ai::provider_status(
        &ai,
        &provider,
        api_key.as_deref().unwrap_or(""),
        base_url.as_deref().unwrap_or(""),
    )
    .await)
}

// ── AI Attachments ────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct AttachmentFile {
    pub name: String,
    pub path: String,
    pub content: String,
    pub bytes: u64,
    pub truncated: bool,
}

/// Read a dropped/selected file as UTF-8 text so it can be attached to an AI
/// chat as context. Rejects directories, oversized files, and binary content.
#[tauri::command]
pub async fn read_attachment(path: String) -> Result<AttachmentFile, String> {
    const MAX_BYTES: u64 = 1024 * 1024; // 1 MB on disk
    const MAX_CHARS: usize = 200_000; // hard cap on characters sent to the model

    let p = std::path::Path::new(&path);
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_string();

    let meta = std::fs::metadata(p).map_err(|e| format!("Can't read file: {}", e))?;
    if !meta.is_file() {
        return Err("Not a file".to_string());
    }
    let bytes = meta.len();
    if bytes > MAX_BYTES {
        return Err(format!(
            "File too large ({:.1} MB). Max 1 MB.",
            bytes as f64 / 1_048_576.0
        ));
    }

    let raw = std::fs::read(p).map_err(|e| format!("Can't read file: {}", e))?;
    // A NUL byte is a strong signal the file is binary, not text.
    if raw.contains(&0) {
        return Err(
            "Binary files aren't supported — attach text files (SQL, CSV, JSON, logs, code)."
                .to_string(),
        );
    }
    let mut content =
        String::from_utf8(raw).map_err(|_| "File isn't valid UTF-8 text".to_string())?;

    let mut truncated = false;
    if content.chars().count() > MAX_CHARS {
        content = content.chars().take(MAX_CHARS).collect();
        truncated = true;
    }

    Ok(AttachmentFile {
        name,
        path,
        content,
        bytes,
        truncated,
    })
}
