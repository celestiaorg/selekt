//! The AI features behind the `ai_*` commands. Each builds a [`Turn`], calls
//! [`run`], and parses the reply.

use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use super::prompts::*;
use super::tools::Toolset;
use super::{keeps_session, persist_llm_message, run, ProviderConfig, Session, ToolScope, Turn};
use crate::app_db::AppDb;
use crate::db::SharedDbManager;
use crate::types::*;

pub async fn ai_assist_stream(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    on_event: Channel<AiStreamEvent>,
    request: AiRequest,
) -> Result<(), String> {
    let started = std::time::Instant::now();
    // Build a lightweight schema context: just table names for orientation.
    // The AI uses list_tables / describe_table tools to discover column details.
    // If the user is viewing a specific table, include focused detail for that table + FK neighbors.
    let mut request = request;
    let mut active_table_detail: Option<String> = None;
    if let Some(ref conn_id) = request.connection_id.clone() {
        let active_schema = request
            .active_schema
            .clone()
            .unwrap_or_else(|| "public".to_string());
        let active_table = request.active_table.clone();
        if let Ok((ctx, focused)) = async {
            let conn = crate::db::get_conn(&db, conn_id).await?;
            let listing = conn.table_listing(&active_schema).await?;
            let focused = if let Some(ref tbl) = active_table {
                conn.focused_schema_context(&active_schema, tbl).await.ok()
            } else {
                None
            };
            Ok::<_, String>((build_lightweight_context(&listing), focused))
        }
        .await
        {
            request.schema_context = ctx;
            active_table_detail = focused;
        }
    }

    let (system_prompt, turn_context) = build_ai_prompts(&request, active_table_detail.as_deref());
    let user_message = with_context(&request.prompt, turn_context.as_deref());
    let has_db = request.connection_id.is_some();
    let conn_id = request.connection_id.clone().unwrap_or_default();
    let session_id = request.session_id.clone().unwrap_or_default();
    let model_id = format!(
        "{}/{}",
        request.provider,
        request.model.as_deref().unwrap_or_default()
    );

    // Load thread history from DB, then record this turn from the prompt on.
    let app_db: State<'_, AppDb> = app.state();
    let db_messages = if !session_id.is_empty() {
        app_db.load_thread_messages(&session_id).unwrap_or_default()
    } else {
        Vec::new()
    };
    let msg_idx = db_messages.last().map_or(0, |m| m.idx + 1);
    if !session_id.is_empty() {
        let _ = app_db.set_session_model(&session_id, &model_id);
    }
    let recorder = {
        let (app, session_id, model_id) = (app.clone(), session_id.clone(), model_id.clone());
        crate::recorder::TurnRecorder::new(msg_idx, move |idx, role, blocks| {
            if !session_id.is_empty() {
                persist_llm_message(
                    &app.state::<AppDb>(),
                    &session_id,
                    idx,
                    role,
                    &model_id,
                    blocks,
                );
            }
        })
        .shared()
    };
    recorder
        .lock()
        .unwrap()
        .prompt(&request.prompt, turn_context.as_deref());

    log::info!(
        "[AI] Starting stream: provider={}, has_db={}, history_len={}",
        request.provider,
        has_db,
        db_messages.len()
    );

    // Agents keep the conversation themselves: resume the stored provider session when
    // it is this provider's. Otherwise (first turn, provider switch, fork) start one and
    // send the transcript. OpenAI-compatible endpoints get the full history every turn.
    let provider = request.provider.as_str();
    let stored_ref = if session_id.is_empty() {
        None
    } else {
        app_db.provider_session_ref(&session_id).ok().flatten()
    };
    let mut resume: Option<&str> = stored_ref
        .as_deref()
        .and_then(|r| r.strip_prefix(provider)?.strip_prefix(':'))
        .filter(|_| keeps_session(provider));

    let cfg = ProviderConfig::new(
        &request.provider,
        &request.api_key,
        &request.model,
        &request.base_url,
    );
    let result = loop {
        let turn = Turn {
            system: &system_prompt,
            prompt: &user_message,
            history: &db_messages,
            tools: has_db.then_some(ToolScope {
                app: &app,
                connection_id: &conn_id,
                toolset: Toolset::Full,
            }),
            on_event: Some(&on_event),
            recorder: Some(&recorder),
            session: resume.map_or(Session::Start, Session::Resume),
        };
        match run(&cfg, &turn).await {
            // A provider session that is gone (deleted, expired, from another install) fails
            // before producing anything: start a fresh one with the transcript instead.
            Err(e) if resume.is_some() && recorder.lock().unwrap().idle() => {
                log::warn!(
                    "[AI] Resuming the {} session failed ({}); starting fresh with the transcript",
                    provider,
                    e
                );
                resume = None;
            }
            other => break other,
        }
    };

    recorder.lock().unwrap().flush();

    match result {
        Ok(reply) => {
            if !session_id.is_empty() {
                let r = reply.session.map(|id| format!("{}:{}", provider, id));
                let _ = app_db.set_provider_session_ref(&session_id, r.as_deref());
            }
            let full_content = reply.text;
            let sql = extract_sql_from_response(&full_content);
            log::info!(
                "[AI] Stream finished successfully ({} chars, sql={})",
                full_content.len(),
                sql.is_some()
            );
            if !session_id.is_empty() {
                // Turn totals go on the turn's last assistant message.
                let last = app_db.load_thread_messages(&session_id).ok().and_then(|m| {
                    m.into_iter()
                        .rev()
                        .find(|m| m.idx > msg_idx && m.role == "assistant")
                });
                if let Some(m) = last {
                    let _ =
                        app_db.set_message_duration(&m.uid, started.elapsed().as_millis() as i64);
                    let _ = app_db.update_message_usage(&m.uid, &reply.usage);
                }
            }

            let _ = on_event.send(AiStreamEvent::Done {
                content: full_content,
                sql,
            });
            Ok(())
        }
        Err(e) => {
            log::error!("[AI] Stream failed: {}", e);
            let _ = on_event.send(AiStreamEvent::Error { message: e.clone() });
            Err(e)
        }
    }
}

// ─── AI Quick Fix (non-streaming) ───

pub async fn ai_quick_fix(request: AiQuickFixRequest) -> Result<AiQuickFixResponse, String> {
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

pub async fn ai_chat_title(request: AiChatTitleRequest) -> Result<String, String> {
    let system_prompt = "You title chat conversations about a database. Given the user's first \
         message, return ONLY a short title (2-6 words, no quotes, no trailing punctuation). \
         Examples: 'Sales dashboard from report_demo', 'Slow orders query', 'Add index on users email'.";
    let user_message = format!(
        "Title this message:\n{}",
        super::tools::truncate_utf8(&request.message, 4000)
    );
    let name = call_ai_simple(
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

pub async fn ai_tab_name(request: AiTabNameRequest) -> Result<String, String> {
    let system_prompt = "You name SQL queries. Given a SQL query, return ONLY a short title \
         (3-5 words, no quotes, no punctuation except spaces). Examples: \
         'Users by order count', 'Recent transactions', 'Product inventory summary'.";

    let user_message = format!("Name this query:\n{}", request.sql);

    let name = call_ai_simple(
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
    let turn = Turn {
        system: &system_prompt,
        prompt: &user_message,
        history: &[],
        tools: Some(ToolScope {
            app: &app,
            connection_id: conn_id,
            toolset: Toolset::Generate,
        }),
        on_event: None,
        recorder: None,
        session: Session::Ephemeral,
    };
    parse_generate_fallback(&run(&cfg, &turn).await?.text)
}

// ─── AI Inline Edit (for codemirror-ai) ───

pub async fn ai_inline_edit(request: AiInlineEditRequest) -> Result<String, String> {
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
    cfg: &ProviderConfig<'_>,
    system_prompt: &str,
    user_message: &str,
) -> Result<String, String> {
    let turn = Turn {
        system: system_prompt,
        prompt: user_message,
        history: &[],
        tools: None,
        on_event: None,
        recorder: None,
        session: Session::Ephemeral,
    };
    run(cfg, &turn).await.map(|r| r.text)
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
    let turn = Turn {
        system: &system_prompt,
        prompt: &user_message,
        history: &[],
        tools: Some(ToolScope {
            app: &app,
            connection_id: conn_id,
            toolset: Toolset::Filter,
        }),
        on_event: None,
        recorder: None,
        session: Session::Ephemeral,
    };
    parse_filter_fallback(&run(&cfg, &turn).await?.text)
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

pub async fn ai_complete_sql(request: AiCompleteSqlRequest) -> Result<String, String> {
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
        &ProviderConfig::new(&provider, &api_key, &model, &base_url),
        system_prompt,
        &user_message,
    )
    .await
}
