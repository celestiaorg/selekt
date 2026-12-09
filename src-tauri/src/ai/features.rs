//! The one-off AI features behind the `ai_*` commands. Each runs [`one_shot`] and
//! parses the reply.

use tauri::{AppHandle, State};

use super::prompts::*;
use super::tools::Toolset;
use super::{one_shot, ProviderConfig};
use crate::db::SharedDbManager;
use crate::types::*;

// ─── AI Quick Fix (non-streaming) ───

pub async fn ai_quick_fix(
    app: AppHandle,
    request: AiQuickFixRequest,
) -> Result<AiQuickFixResponse, String> {
    let db_name = request.db_type.label();
    let extra_rule = if request.db_type == DbKind::Sqlite {
        " Write valid SQLite SQL only — no ::type casts, no ILIKE, no INTERVAL, no schema-qualified table names."
    } else {
        ""
    };
    let system_prompt = format!(
        "You are a {db_name} error fixer. Given a query and its error, return ONLY a JSON object \
         with two fields: \"fixed_sql\" containing the corrected SQL, and \"explanation\" with a \
         brief one-sentence explanation of what was wrong. No markdown, no code fences, just raw JSON.{extra_rule}\n\n\
         DATABASE SCHEMA:\n{}",
        request.schema_context
    );

    let user_message = format!(
        "Fix this query:\n```sql\n{}\n```\n\nError: {}",
        request.query, request.error
    );

    let response_text = call_ai_simple(
        &app,
        &ProviderConfig::new(
            &request.provider,
            &request.api_key,
            &request.model,
            &request.base_url,
        ),
        &system_prompt,
        &user_message,
    )
    .await?;

    let cleaned = response_text
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    match serde_json::from_str::<AiQuickFixResponse>(cleaned) {
        Ok(fix) => Ok(fix),
        Err(_) => {
            if let Some(sql) = extract_sql_from_response(&response_text) {
                Ok(AiQuickFixResponse {
                    fixed_sql: sql,
                    explanation: "Fixed the query".to_string(),
                })
            } else {
                Err(format!(
                    "Failed to parse fix response: {}",
                    &response_text[..response_text.len().min(200)]
                ))
            }
        }
    }
}

// ─── AI Explain Plan ───

pub async fn ai_explain_plan(
    app: AppHandle,
    request: crate::types::AiExplainPlanRequest,
) -> Result<crate::types::AiExplainPlanResponse, String> {
    let system_prompt = format!(
        "You are a PostgreSQL query performance expert. Analyze the EXPLAIN plan and return ONLY \
         a JSON object with these fields:\n\
         - \"summary\": A 2-3 sentence plain-English explanation of what the query does and how the \
           database executes it. Mention total execution time if available.\n\
         - \"bottlenecks\": An array of strings, each describing a specific performance issue found \
           in the plan (e.g. sequential scans on large tables, high row removal from filters, \
           nested loops with many iterations, sort operations on large sets). Empty array if the \
           plan looks efficient.\n\
         - \"suggestions\": An array of objects, each with \"description\" (what to do and why) and \
           optionally \"sql\" (the DDL/DML to implement it, e.g. CREATE INDEX). Empty array if no \
           improvements are needed.\n\n\
         No markdown, no code fences, just raw JSON.\n\n\
         DATABASE SCHEMA:\n{}",
        request.schema_context
    );

    let user_message = format!(
        "Analyze this query plan:\n\nSQL:\n```sql\n{}\n```\n\nEXPLAIN output:\n```json\n{}\n```",
        request.sql, request.plan_json
    );

    let response_text = call_ai_simple(
        &app,
        &ProviderConfig::new(
            &request.provider,
            &request.api_key,
            &request.model,
            &request.base_url,
        ),
        &system_prompt,
        &user_message,
    )
    .await?;

    let cleaned = response_text
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    match serde_json::from_str::<crate::types::AiExplainPlanResponse>(cleaned) {
        Ok(result) => Ok(result),
        Err(_) => Ok(crate::types::AiExplainPlanResponse {
            summary: response_text.trim().to_string(),
            bottlenecks: vec![],
            suggestions: vec![],
        }),
    }
}

// ─── AI Tab Naming (non-streaming) ───

pub(crate) const CHAT_TITLE_SYSTEM: &str = "You title chat conversations about a database. Given the user's first \
     message, return ONLY a short title (2-6 words, no quotes, no trailing punctuation). \
     Examples: 'Sales dashboard from report_demo', 'Slow orders query', 'Add index on users email'.";

pub(crate) fn chat_title_prompt(message: &str) -> String {
    format!(
        "Title this message:\n{}",
        super::tools::truncate_utf8(message, 4000)
    )
}

pub async fn ai_chat_title(app: AppHandle, request: AiChatTitleRequest) -> Result<String, String> {
    let system_prompt = CHAT_TITLE_SYSTEM;
    let user_message = chat_title_prompt(&request.message);
    let name = call_ai_simple(
        &app,
        &ProviderConfig::new(
            &request.provider,
            &request.api_key,
            &request.model,
            &request.base_url,
        ),
        system_prompt,
        &user_message,
    )
    .await?;
    Ok(name
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_string())
}

pub async fn ai_tab_name(app: AppHandle, request: AiTabNameRequest) -> Result<String, String> {
    let system_prompt = "You name SQL queries. Given a SQL query, return ONLY a short title \
         (3-5 words, no quotes, no punctuation except spaces). Examples: \
         'Users by order count', 'Recent transactions', 'Product inventory summary'.";

    let user_message = format!("Name this query:\n{}", request.sql);

    let name = call_ai_simple(
        &app,
        &ProviderConfig::new(
            &request.provider,
            &request.api_key,
            &request.model,
            &request.base_url,
        ),
        system_prompt,
        &user_message,
    )
    .await?;

    Ok(name.trim().trim_matches('"').trim_matches('\'').to_string())
}

pub(crate) fn parse_generate_fallback(text: &str) -> Result<AiGenerateSqlResponse, String> {
    let cleaned = text
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    if let Ok(resp) = serde_json::from_str::<AiGenerateSqlResponse>(cleaned) {
        return Ok(resp);
    }
    if let Some(sql) = extract_sql_from_response(text) {
        return Ok(AiGenerateSqlResponse {
            sql,
            explanation: "Generated query".to_string(),
        });
    }
    Err(format!(
        "Failed to parse response: {}",
        &text[..text.len().min(300)]
    ))
}

pub async fn ai_generate_sql(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    request: AiGenerateSqlRequest,
) -> Result<AiGenerateSqlResponse, String> {
    let conn_id = &request.connection_id;

    let conn = crate::db::get_conn(&db, conn_id).await?;
    let kind = conn.kind();
    let table_listing = conn.table_overview().await?;

    let system_prompt = build_generate_sql_system_prompt(&table_listing, kind);

    let user_message = if let Some(ref existing) = request.current_sql {
        if !existing.trim().is_empty() {
            format!(
                "Current query in the editor:\n```sql\n{}\n```\n\nInstruction: {}",
                existing, request.prompt
            )
        } else {
            request.prompt.clone()
        }
    } else {
        request.prompt.clone()
    };

    let cfg = ProviderConfig::new(
        &request.provider,
        &request.api_key,
        &request.model,
        &request.base_url,
    );
    let tools = Some((conn_id.as_str(), Toolset::Generate));
    parse_generate_fallback(&one_shot(&app, &cfg, &system_prompt, &user_message, tools).await?)
}

// ─── AI Inline Edit (for codemirror-ai) ───

pub async fn ai_inline_edit(
    app: AppHandle,
    request: AiInlineEditRequest,
) -> Result<String, String> {
    let db_name = request.db_type.label();
    let extra_rule = if request.db_type == DbKind::Sqlite {
        " Write valid SQLite SQL only — no ::type casts, no ILIKE, no INTERVAL, no schema-qualified table names."
    } else {
        ""
    };
    let system_prompt = format!(
        "You are a {db_name} SQL editor. The user will give you a selected piece of SQL code \
         with surrounding context and an instruction. Return ONLY the replacement SQL code — \
         no explanations, no markdown fences, no commentary. The output must be valid SQL that \
         can be inserted directly in place of the selection.{extra_rule}\n\n\
         DATABASE SCHEMA:\n{}",
        request.schema_context
    );

    let user_message = format!(
        "INSTRUCTION: {}\n\n\
         CODE BEFORE SELECTION:\n{}\n\n\
         SELECTED CODE:\n{}\n\n\
         CODE AFTER SELECTION:\n{}\n\n\
         Return ONLY the replacement for the selected code.",
        request.prompt, request.code_before, request.selection, request.code_after
    );

    let result = call_ai_simple(
        &app,
        &ProviderConfig::new(
            &request.provider,
            &request.api_key,
            &request.model,
            &request.base_url,
        ),
        &system_prompt,
        &user_message,
    )
    .await?;

    let trimmed = result
        .trim()
        .trim_start_matches("```sql")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    Ok(trimmed.to_string())
}

/// Simple non-streaming AI call shared by quick-fix and tab-naming.
pub(crate) async fn call_ai_simple(
    app: &AppHandle,
    cfg: &ProviderConfig<'_>,
    system_prompt: &str,
    user_message: &str,
) -> Result<String, String> {
    one_shot(app, cfg, system_prompt, user_message, None).await
}

pub(crate) fn extract_sql_from_response(text: &str) -> Option<String> {
    let mut in_sql_block = false;
    let mut sql_lines = Vec::new();

    for line in text.lines() {
        if line.trim().starts_with("```sql") {
            in_sql_block = true;
            continue;
        }
        if in_sql_block && line.trim() == "```" {
            break;
        }
        if in_sql_block {
            sql_lines.push(line);
        }
    }

    if sql_lines.is_empty() {
        None
    } else {
        Some(sql_lines.join("\n"))
    }
}

pub async fn ai_resolve_filter(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    request: AiFilterRequest,
) -> Result<AiFilterResponse, String> {
    let conn_id = &request.connection_id;

    // Build focused context: just this table + FK neighbors (not the full DB schema)
    let conn = crate::db::get_conn(&db, conn_id).await?;
    let focused_context = conn
        .focused_schema_context(&request.schema, &request.table)
        .await?;
    let kind = conn.kind();
    let system_prompt =
        build_filter_system_prompt(&request.schema, &request.table, &focused_context, kind);
    let user_message = if kind == DbKind::Sqlite {
        format!(
            "Table: \"{}\".\nFilter: {}",
            request.table, request.natural_language
        )
    } else {
        format!(
            "Table: \"{}\".\"{}\".\nFilter: {}",
            request.schema, request.table, request.natural_language
        )
    };
    let cfg = ProviderConfig::new(
        &request.provider,
        &request.api_key,
        &request.model,
        &request.base_url,
    );
    let tools = Some((conn_id.as_str(), Toolset::Filter));
    parse_filter_fallback(&one_shot(&app, &cfg, &system_prompt, &user_message, tools).await?)
}

pub(crate) fn parse_filter_fallback(text: &str) -> Result<AiFilterResponse, String> {
    let cleaned = text
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    if let Ok(resp) = serde_json::from_str::<AiFilterResponse>(cleaned) {
        return Ok(resp);
    }
    if let Some(sql) = extract_sql_from_response(text) {
        return Ok(AiFilterResponse {
            sql,
            explanation: "Resolved from natural language".to_string(),
        });
    }
    Err(format!(
        "Failed to parse filter response: {}",
        &text[..text.len().min(300)]
    ))
}

// ─── AI Ghost-Text Completion ───

pub async fn ai_complete_sql(
    app: AppHandle,
    request: AiCompleteSqlRequest,
) -> Result<String, String> {
    let db_name = request.db_type.label();
    let system_prompt = format!(
        "You are a {db_name} autocomplete engine. The user's cursor is at <CURSOR>. Return ONLY the \
         text to insert at the cursor to continue the SQL — no repetition of the existing text, no \
         explanations, no markdown fences. Keep it short (at most a few lines). Return an empty \
         response if nothing useful fits.\n\n\
         DATABASE SCHEMA:\n{}",
        request.schema_context
    );
    let user_message = format!("{}<CURSOR>{}", request.prefix, request.suffix);

    let result = call_ai_simple(
        &app,
        &ProviderConfig::new(
            &request.provider,
            &request.api_key,
            &request.model,
            &request.base_url,
        ),
        &system_prompt,
        &user_message,
    )
    .await?;

    let mut text = result.as_str();
    if let Some(rest) = text.trim_start().strip_prefix("```") {
        text = rest.trim_start_matches("sql").trim_start_matches('\n');
    }
    Ok(text
        .trim_end()
        .trim_end_matches("```")
        .trim_end()
        .to_string())
}

// ─── AI Connection Troubleshooter ───

pub async fn ai_troubleshoot_connection(
    app: AppHandle,
    error: String,
    details: String,
    provider: String,
    api_key: String,
    model: Option<String>,
    base_url: Option<String>,
) -> Result<String, String> {
    let system_prompt = "You are a database connection troubleshooter for a desktop SQL client. \
        Given a connection error and the (non-secret) connection parameters, explain the most likely \
        causes and concrete steps to fix them, most likely first. Be concise: a short markdown list, \
        no preamble. Never ask the user to share passwords or keys.";
    let user_message = format!(
        "Connection error:\n{}\n\nConnection parameters:\n{}",
        error, details
    );
    call_ai_simple(
        &app,
        &ProviderConfig::new(&provider, &api_key, &model, &base_url),
        system_prompt,
        &user_message,
    )
    .await
}
