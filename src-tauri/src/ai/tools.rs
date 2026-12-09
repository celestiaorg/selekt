use saddler::{ToolCallMeta, ToolHost, ToolOutcome, ToolSpec};
use serde_json::{json, Value};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

use super::send;
use crate::app_db::AppDb;
use crate::db::SharedDbManager;
use crate::report::{self, REPORT_BUSY, REPORT_ROW_LIMIT, REPORT_SAVE_ATTEMPTS};
use crate::types::AiStreamEvent;

/// A tool definition in MCP shape; the OpenAI and MCP wire forms derive from it.
pub struct Tool {
    pub name: &'static str,
    description: &'static str,
    input_schema: &'static str,
}

impl Tool {
    pub fn schema(&self) -> Value {
        serde_json::from_str(self.input_schema).expect("tool input_schema is valid JSON")
    }

    pub fn to_openai(&self) -> Value {
        json!({"type": "function", "function": {
            "name": self.name, "description": self.description, "parameters": self.schema(),
        }})
    }

    pub fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.into(),
            description: self.description.into(),
            schema: self.schema(),
        }
    }
}

/// The MCP server name the tools are served under (`mcp__selekt__<tool>`).
pub const SERVER: &str = "selekt";

fn qualified(name: &str) -> String {
    format!("mcp__{SERVER}__{name}")
}

/// Selekt's tools for one turn on one connection. UI actions go to `ui`.
pub struct SelektTools {
    pub app: AppHandle,
    pub connection_id: String,
    pub toolset: Toolset,
    pub ui: Option<Channel<AiStreamEvent>>,
    pub recorder: Option<crate::recorder::SharedRecorder>,
}

#[async_trait::async_trait]
impl ToolHost for SelektTools {
    fn tools(&self, allowed: Option<&[String]>) -> Vec<ToolSpec> {
        self.toolset
            .tools()
            .filter(|t| allowed.is_none_or(|a| a.contains(&qualified(t.name))))
            .map(Tool::spec)
            .collect()
    }

    async fn call(&self, name: &str, args: &str, meta: ToolCallMeta) -> ToolOutcome {
        let name = name.rsplit("__").next().unwrap_or(name);
        let input: Value = serde_json::from_str(args).unwrap_or_else(|_| json!({}));
        let call_id = if meta.call_id.is_empty() {
            format!("mcp-{}", uuid::Uuid::now_v7())
        } else {
            meta.call_id.clone()
        };
        send(
            self.ui.as_ref(),
            AiStreamEvent::ToolCall {
                name: name.to_string(),
                input: input.to_string(),
            },
        );
        if let Some(r) = &self.recorder {
            r.lock().unwrap().tool_use(&call_id, name, input.clone());
        }
        let result = execute(
            &self.app,
            &self.connection_id,
            self.toolset,
            name,
            &input,
            self.ui.as_ref(),
        )
        .await;
        let (summary, full, is_err) = match &result {
            Ok(text) => (truncate_utf8(text, 200), text.clone(), false),
            Err(e) => (format!("Error: {e}"), format!("Error: {e}"), true),
        };
        send(
            self.ui.as_ref(),
            AiStreamEvent::ToolResult {
                name: name.to_string(),
                summary,
            },
        );
        if let Some(r) = &self.recorder {
            r.lock().unwrap().tool_result(&call_id, &full, is_err);
        }
        match result {
            Ok(text) => ToolOutcome {
                text,
                ..Default::default()
            },
            Err(e) => ToolOutcome {
                text: format!("Error: {e}"),
                is_error: true,
                ..Default::default()
            },
        }
    }
}

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "run_readonly_query",
        description: "Execute a read-only SQL query against the connected database. Returns up to 50 rows. Use for sampling data, checking counts, verifying query correctness.",
        input_schema: r#"{"type":"object","properties":{"sql":{"type":"string","description":"The SELECT query to execute"}},"required":["sql"]}"#,
    },
    Tool {
        name: "explain_query",
        description: "Run EXPLAIN ANALYZE on a query to get its execution plan. Use for performance analysis and optimization.",
        input_schema: r#"{"type":"object","properties":{"sql":{"type":"string","description":"The SQL query to explain"}},"required":["sql"]}"#,
    },
    Tool {
        name: "list_databases",
        description: "List all databases on the server. Use to find which database to connect to.",
        input_schema: r#"{"type":"object","properties":{},"required":[]}"#,
    },
    Tool {
        name: "list_schemas",
        description: "List all schemas in the current database, indicating which are user schemas vs system schemas.",
        input_schema: r#"{"type":"object","properties":{},"required":[]}"#,
    },
    Tool {
        name: "list_tables",
        description: "List all tables and views in a schema. Returns table names, types, and estimated row counts.",
        input_schema: r#"{"type":"object","properties":{"schema":{"type":"string","description":"The schema name (defaults to public)","default":"public"}},"required":[]}"#,
    },
    Tool {
        name: "describe_table",
        description: "Get detailed structure of a table: columns (name, type, nullable, default, PK), indexes, and constraints.",
        input_schema: r#"{"type":"object","properties":{"schema":{"type":"string","description":"The schema name","default":"public"},"table":{"type":"string","description":"The table name"}},"required":["table"]}"#,
    },
    Tool {
        name: "open_table",
        description: "Open a table's data view in the app. Use when the user wants to see/browse a table's data.",
        input_schema: r#"{"type":"object","properties":{"schema":{"type":"string","description":"The schema name","default":"public"},"table":{"type":"string","description":"The table name"}},"required":["table"]}"#,
    },
    Tool {
        name: "open_table_structure",
        description: "Open a table's structure view in the app showing columns, indexes, and constraints.",
        input_schema: r#"{"type":"object","properties":{"schema":{"type":"string","description":"The schema name","default":"public"},"table":{"type":"string","description":"The table name"}},"required":["table"]}"#,
    },
    Tool {
        name: "create_query_tab",
        description: "Open a new SQL query tab in the editor, optionally pre-filled with SQL.",
        input_schema: r#"{"type":"object","properties":{"sql":{"type":"string","description":"SQL to pre-fill in the editor (optional)"},"title":{"type":"string","description":"Tab title (optional)"}},"required":[]}"#,
    },
    Tool {
        name: "set_editor_sql",
        description: "Write SQL into the active query tab, replacing whatever is there. Opens a new query tab only if no query tab is active. Use this to put a query in the editor for the user to review. Always prefer this over showing SQL in your text response.",
        input_schema: r#"{"type":"object","properties":{"sql":{"type":"string","description":"The SQL to write into the editor"}},"required":["sql"]}"#,
    },
    Tool {
        name: "run_sql",
        description: "Write SQL into the active query tab and execute it immediately, replacing whatever is there. Returns the query results. Reuses the current query tab so multiple run_sql calls iterate in-place rather than opening new tabs. IMPORTANT: For destructive operations (DROP, DELETE, TRUNCATE, ALTER), always warn the user and ask for confirmation first.",
        input_schema: r#"{"type":"object","properties":{"sql":{"type":"string","description":"The SQL to execute"}},"required":["sql"]}"#,
    },
    Tool {
        name: "switch_tab",
        description: "Switch to an existing tab by matching its title. Use to navigate between open tabs.",
        input_schema: r#"{"type":"object","properties":{"title":{"type":"string","description":"The tab title (or substring) to switch to"}},"required":["title"]}"#,
    },
    Tool {
        name: "switch_schema",
        description: "Change the active schema in the sidebar browser.",
        input_schema: r#"{"type":"object","properties":{"schema":{"type":"string","description":"The schema name to switch to"}},"required":["schema"]}"#,
    },
    Tool {
        name: "filter_table",
        description: "Apply a WHERE clause filter to the currently open table view. Opens the table first if not already open. Use when the user asks to filter, search, or find rows in a table.",
        input_schema: r#"{"type":"object","properties":{"schema":{"type":"string","description":"Schema name","default":"public"},"table":{"type":"string","description":"Table name"},"filter":{"type":"string","description":"SQL WHERE clause without the WHERE keyword, e.g. \"status = 'active' AND age > 18\". Pass empty string to clear the filter."}},"required":["table","filter"]}"#,
    },
    Tool {
        name: "sort_table",
        description: "Sort the currently open table view by a column. Opens the table first if not already open.",
        input_schema: r#"{"type":"object","properties":{"schema":{"type":"string","description":"Schema name","default":"public"},"table":{"type":"string","description":"Table name"},"column":{"type":"string","description":"Column name to sort by"},"direction":{"type":"string","enum":["ASC","DESC"],"description":"Sort direction","default":"ASC"}},"required":["table","column"]}"#,
    },
    Tool {
        name: "export_csv",
        description: "Export query results to a CSV file. Opens a save dialog for the user to choose where to save. Use when the user asks to export, download, or save data as CSV.",
        input_schema: r#"{"type":"object","properties":{"sql":{"type":"string","description":"The SQL query whose results to export"}},"required":["sql"]}"#,
    },
    Tool {
        name: "export_json",
        description: "Export query results to a JSON file. Opens a save dialog for the user to choose where to save. Use when the user asks to export, download, or save data as JSON.",
        input_schema: r#"{"type":"object","properties":{"sql":{"type":"string","description":"The SQL query whose results to export"}},"required":["sql"]}"#,
    },
    Tool {
        name: "copy_results",
        description: "Copy current query results to the clipboard as tab-separated text. Use when the user asks to copy results.",
        input_schema: r#"{"type":"object","properties":{},"required":[]}"#,
    },
    Tool {
        name: "show_widget",
        description: "Run a SQL query and render the result inline in the chat as a single widget — any widget a report can hold (kpi, chart, table, pivot, heatmap, map). The query runs server-side and the rows never pass through you, so this is efficient even for large results. Use it for one-off answers; use create_report when the user wants a saved, multi-widget report or dashboard. The result lists the row count and columns, or the query error.",
        input_schema: r#"{"type":"object","properties":{"type":{"type":"string","enum":["kpi","chart","table","pivot","heatmap","map"],"description":"kpi: single headline number (one row; or several ordered rows with x_key for a trend sparkline, where the last row is current and the one before is the comparison). chart: bar/line/etc. table: rows (column_formats per column). pivot: cross-tab of row_key x column_key summing value_key. heatmap: pivot shaded by value. map: countries (region_key = country name or ISO alpha-2/numeric code, value_key) or points (lat_key, lng_key, optional value_key/label_key)."},"title":{"type":"string"},"sql":{"type":"string","description":"Query whose rows feed the widget"},"format":{"type":"string","description":"Number format: number | integer | compact | percent | currency | currency:<ISO code>"},"value_key":{"type":"string","description":"kpi/pivot/heatmap/map: value column (kpi defaults to first numeric column)"},"compare_key":{"type":"string","description":"kpi: column holding the previous-period value for a % change"},"compare_label":{"type":"string","description":"kpi: e.g. 'vs last month'"},"target_key":{"type":"string","description":"kpi: column holding a goal; shows a progress bar"},"lower_is_better":{"type":"boolean","description":"kpi: color decreases green (e.g. churn, latency)"},"chart_type":{"type":"string","enum":["bar","horizontal_bar","line","area","pie","scatter","combo","funnel"],"description":"chart: type. combo mixes bars and lines via series[].type"},"x_key":{"type":"string","description":"chart: label/X column. kpi: ordering column for trend mode"},"y_key":{"type":"string","description":"chart: primary value column"},"series":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string"},"label":{"type":"string"},"type":{"type":"string","enum":["bar","line","area"]}}},"description":"chart: multiple value columns (type used by combo)"},"stacked":{"type":"boolean","description":"chart: stack series (bar/horizontal_bar/area)"},"column_formats":{"type":"object","additionalProperties":{"type":"string"},"description":"table: column name -> number format"},"row_key":{"type":"string","description":"pivot/heatmap: row label column"},"column_key":{"type":"string","description":"pivot/heatmap: column label column"},"mode":{"type":"string","enum":["countries","points"],"description":"map: mode"},"region_key":{"type":"string","description":"map countries: country column"},"lat_key":{"type":"string"},"lng_key":{"type":"string"},"label_key":{"type":"string"}},"required":["type","sql"]}"#,
    },
    Tool {
        name: "create_report",
        description: "Build or revise a saved report (dashboard) and open it in its own tab. Use for reports, dashboards, summaries, or analyses that combine narrative with KPIs, charts, and tables. Queries run server-side; results never pass through you. The tool result lists each block's row count and columns or its error, so you can fix problems with edit_report. Layout: blocks flow left-to-right in a 12-column grid; set width to place them side by side (e.g. four quarter-width KPIs, then two half-width charts, then a full-width table). Filters: declare filters and reference them in any block SQL as {{name}} (unquoted; it becomes a properly quoted literal, or NULL when empty), e.g. WHERE created_at >= {{start_date}} AND ({{region}} IS NULL OR region = {{region}}). Formats for numbers: number, integer, compact, percent (0.12 -> 12%), currency (USD) or currency:EUR, etc.",
        input_schema: r#"{"type":"object","properties":{"report_id":{"type":"string","description":"Rewrite this existing report from scratch. Prefer edit_report for changes; omit to create a new report."},"title":{"type":"string","description":"Report title"},"filters":{"type":"array","description":"Optional user-adjustable inputs shown above the report","items":{"type":"object","properties":{"name":{"type":"string","description":"Placeholder name used as {{name}} in SQL"},"label":{"type":"string"},"type":{"type":"string","enum":["date","text","number","select"]},"default":{"type":"string","description":"Initial value (YYYY-MM-DD for dates). Omit for no filter (NULL)."},"options":{"type":"array","items":{"type":"string"},"description":"select: fixed options"},"options_sql":{"type":"string","description":"select: query whose first column supplies the options"}},"required":["name","type"]}},"blocks":{"type":"array","description":"Ordered report blocks","items":{"type":"object","properties":{"type":{"type":"string","enum":["markdown","kpi","chart","table","pivot","heatmap","map"],"description":"markdown: narrative text. kpi: single headline number (one row; or several ordered rows with x_key for a trend sparkline, where the last row is current and the one before is the comparison). chart: bar/line/etc. table: rows (column_formats per column). pivot: cross-tab of row_key x column_key summing value_key. heatmap: pivot shaded by value. map: countries (region_key = country name or ISO alpha-2/numeric code, value_key) or points (lat_key, lng_key, optional value_key/label_key)."},"width":{"type":"string","enum":["full","two_thirds","half","third","quarter"],"description":"Grid width (default full; kpi defaults to quarter)"},"title":{"type":"string"},"text":{"type":"string","description":"markdown: content"},"sql":{"type":"string","description":"Query for every non-markdown block; may use {{filter}} placeholders"},"format":{"type":"string","description":"Number format: number | integer | compact | percent | currency | currency:<ISO code>"},"value_key":{"type":"string","description":"kpi/pivot/heatmap/map: value column (kpi defaults to first numeric column)"},"compare_key":{"type":"string","description":"kpi: column holding the previous-period value for a % change"},"compare_label":{"type":"string","description":"kpi: e.g. 'vs last month'"},"target_key":{"type":"string","description":"kpi: column holding a goal; shows a progress bar"},"lower_is_better":{"type":"boolean","description":"kpi: color decreases green (e.g. churn, latency)"},"chart_type":{"type":"string","enum":["bar","horizontal_bar","line","area","pie","scatter","combo","funnel"],"description":"chart: type. combo mixes bars and lines via series[].type"},"x_key":{"type":"string","description":"chart: label/X column. kpi: ordering column for trend mode"},"y_key":{"type":"string","description":"chart: primary value column"},"series":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string"},"label":{"type":"string"},"type":{"type":"string","enum":["bar","line","area"]}}},"description":"chart: multiple value columns (type used by combo)"},"stacked":{"type":"boolean","description":"chart: stack series (bar/horizontal_bar/area)"},"column_formats":{"type":"object","additionalProperties":{"type":"string"},"description":"table: column name -> number format"},"row_key":{"type":"string","description":"pivot/heatmap: row label column"},"column_key":{"type":"string","description":"pivot/heatmap: column label column"},"mode":{"type":"string","enum":["countries","points"],"description":"map: mode"},"region_key":{"type":"string","description":"map countries: country column"},"lat_key":{"type":"string"},"lng_key":{"type":"string"},"label_key":{"type":"string"}},"required":["type"]}}},"required":["title","blocks"]}"#,
    },
    Tool {
        name: "get_report",
        description: "Read a saved report's definition (title, filters, and every block with its id, type, and SQL) so you can edit it. Call without report_id to list saved reports for this connection. Only needed when the block ids aren't already in this conversation.",
        input_schema: r#"{"type":"object","properties":{"report_id":{"type":"string","description":"Report to read; omit to list saved reports"}},"required":[]}"#,
    },
    Tool {
        name: "edit_report",
        description: "Make targeted changes to a saved report instead of resending it with create_report. Ops apply in order and are all-or-nothing; target blocks by their exact 6-character id (e.g. k7q2xf) as returned by create_report/get_report; copy ids verbatim, never guess them. update: shallow-merge fields into a block (set a field to null to remove it). replace: swap a block's whole definition, keeping its id. add: insert a new block after/before a block id (default: end). remove: delete a block. move: reposition a block after/before another id. set_title / set_filters: change report title or replace the whole filters list. The report re-runs and reopens in the app; the result lists every block's id with its row count or error.",
        input_schema: r#"{"type":"object","properties":{"report_id":{"type":"string"},"ops":{"type":"array","items":{"type":"object","properties":{"op":{"type":"string","enum":["update","replace","add","remove","move","set_title","set_filters"]},"id":{"type":"string","description":"Target block id (update, replace, remove, move)"},"after":{"type":"string","description":"add/move: place after this block id"},"before":{"type":"string","description":"add/move: place before this block id"},"block":{"type":"object","properties":{"type":{"type":"string","enum":["markdown","kpi","chart","table","pivot","heatmap","map"],"description":"markdown: narrative text. kpi: single headline number (one row; or several ordered rows with x_key for a trend sparkline, where the last row is current and the one before is the comparison). chart: bar/line/etc. table: rows (column_formats per column). pivot: cross-tab of row_key x column_key summing value_key. heatmap: pivot shaded by value. map: countries (region_key = country name or ISO alpha-2/numeric code, value_key) or points (lat_key, lng_key, optional value_key/label_key)."},"width":{"type":"string","enum":["full","two_thirds","half","third","quarter"],"description":"Grid width (default full; kpi defaults to quarter)"},"title":{"type":"string"},"text":{"type":"string","description":"markdown: content"},"sql":{"type":"string","description":"Query for every non-markdown block; may use {{filter}} placeholders"},"format":{"type":"string","description":"Number format: number | integer | compact | percent | currency | currency:<ISO code>"},"value_key":{"type":"string","description":"kpi/pivot/heatmap/map: value column (kpi defaults to first numeric column)"},"compare_key":{"type":"string","description":"kpi: column holding the previous-period value for a % change"},"compare_label":{"type":"string","description":"kpi: e.g. 'vs last month'"},"target_key":{"type":"string","description":"kpi: column holding a goal; shows a progress bar"},"lower_is_better":{"type":"boolean","description":"kpi: color decreases green (e.g. churn, latency)"},"chart_type":{"type":"string","enum":["bar","horizontal_bar","line","area","pie","scatter","combo","funnel"],"description":"chart: type. combo mixes bars and lines via series[].type"},"x_key":{"type":"string","description":"chart: label/X column. kpi: ordering column for trend mode"},"y_key":{"type":"string","description":"chart: primary value column"},"series":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string"},"label":{"type":"string"},"type":{"type":"string","enum":["bar","line","area"]}}},"description":"chart: multiple value columns (type used by combo)"},"stacked":{"type":"boolean","description":"chart: stack series (bar/horizontal_bar/area)"},"column_formats":{"type":"object","additionalProperties":{"type":"string"},"description":"table: column name -> number format"},"row_key":{"type":"string","description":"pivot/heatmap: row label column"},"column_key":{"type":"string","description":"pivot/heatmap: column label column"},"mode":{"type":"string","enum":["countries","points"],"description":"map: mode"},"region_key":{"type":"string","description":"map countries: country column"},"lat_key":{"type":"string"},"lng_key":{"type":"string"},"label_key":{"type":"string"}},"description":"update: only the fields to change. replace/add: a full block definition (same shape as create_report blocks)."},"title":{"type":"string","description":"set_title"},"filters":{"type":"array","items":{"type":"object"},"description":"set_filters: the complete new filters list (same shape as create_report filters)"}},"required":["op"]}}},"required":["report_id","ops"]}"#,
    },
];

/// The tools a turn may use. `Generate` and `Filter` are read-only subsets
/// that end with a structured answer (see [`Finish`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Toolset {
    Full,
    Generate,
    Filter,
}

const INVESTIGATE: &[&str] = &[
    "run_readonly_query",
    "describe_table",
    "list_tables",
    "list_schemas",
];

/// How a structured turn returns its answer: by calling `tool` (OpenAI), or,
/// for agents without that tool, as JSON text as asked by `text_hint`.
pub struct Finish {
    pub tool: Tool,
    pub text_hint: &'static str,
    pub exhausted: &'static str,
}

const ANSWER_SCHEMA: &str = r#"{"type":"object","properties":{"sql":{"type":"string","description":"The complete SQL query"},"explanation":{"type":"string","description":"One sentence explaining what the query does"}},"required":["sql","explanation"],"additionalProperties":false}"#;

const RESOLVE_QUERY: Finish = Finish {
    tool: Tool {
        name: "resolve_query",
        description: "Return the final generated SQL query. MUST be called exactly once to deliver the result.",
        input_schema: ANSWER_SCHEMA,
    },
    text_hint: "Use the available tools to investigate the database schema, then respond with ONLY a JSON object \
        containing \"sql\" and \"explanation\" fields. No markdown, no code fences, just raw JSON.",
    exhausted: "Query generation exceeded maximum rounds",
};

const RESOLVE_FILTER: Finish = Finish {
    tool: Tool {
        name: "resolve_filter",
        description:
            "Return the final filter query. MUST be called exactly once to deliver the result.",
        input_schema: r#"{"type":"object","properties":{"sql":{"type":"string","description":"Complete SELECT query returning matching rows"},"explanation":{"type":"string","description":"One sentence explaining what the query does"}},"required":["sql","explanation"],"additionalProperties":false}"#,
    },
    text_hint: "Respond with ONLY a JSON object containing \"sql\" (the full SELECT query) \
        and \"explanation\" fields. No markdown, no code fences, just raw JSON.",
    exhausted: "Filter resolution exceeded maximum rounds",
};

impl Toolset {
    pub fn allows(self, name: &str) -> bool {
        self == Toolset::Full || INVESTIGATE.contains(&name)
    }

    pub fn tools(self) -> impl Iterator<Item = &'static Tool> {
        TOOLS.iter().filter(move |t| self.allows(t.name))
    }

    /// The `allowed_tools` entries for this toolset.
    pub fn allowed(self) -> Vec<String> {
        self.tools().map(|t| qualified(t.name)).collect()
    }

    pub fn finish(self) -> Option<&'static Finish> {
        match self {
            Toolset::Full => None,
            Toolset::Generate => Some(&RESOLVE_QUERY),
            Toolset::Filter => Some(&RESOLVE_FILTER),
        }
    }
}

/// Run one of `toolset`'s tools against `connection_id`. Shared by the
/// OpenAI tool loop and the MCP server.
pub(crate) async fn execute(
    app: &AppHandle,
    connection_id: &str,
    toolset: Toolset,
    tool_name: &str,
    tool_input: &Value,
    on_event: Option<&Channel<AiStreamEvent>>,
) -> Result<String, String> {
    if !toolset.allows(tool_name) {
        return Err(format!("Unknown tool: {}", tool_name));
    }
    let db = app.state::<SharedDbManager>().inner().clone();
    let conn = crate::db::get_conn(&db, connection_id).await?;

    match tool_name {
        "open_table"
        | "open_table_structure"
        | "create_query_tab"
        | "set_editor_sql"
        | "switch_tab"
        | "switch_schema"
        | "copy_results"
        | "filter_table"
        | "sort_table" => {
            send(
                on_event,
                AiStreamEvent::UiAction {
                    action: tool_name.to_string(),
                    params: tool_input.to_string(),
                },
            );
            let label = tool_name.replace('_', " ");
            Ok(format!(
                "Done. UI action '{}' dispatched to the app.",
                label
            ))
        }

        "run_sql" => {
            let sql = tool_input["sql"].as_str().ok_or("Missing sql parameter")?;
            let session = crate::db::get_session(&db, connection_id).await?;
            send(
                on_event,
                AiStreamEvent::UiAction {
                    action: "run_sql".to_string(),
                    params: tool_input.to_string(),
                },
            );
            session.run_sql_text(sql).await
        }

        "show_widget" => {
            if tool_input["sql"].as_str().is_none() {
                return Err("Missing sql parameter".into());
            }
            if tool_input["type"].as_str().is_none_or(|t| t == "markdown") {
                return Err("type must be one of kpi, chart, table, pivot, heatmap, map".into());
            }
            let spec = serde_json::json!({"blocks": [tool_input]});
            let (mut result, _) =
                report::run_report(&db, connection_id, &spec, &serde_json::json!({})).await;
            let block = result["blocks"][0].take();
            if let Some(e) = block["error"].as_str() {
                return Err(format!("Query error: {}", e));
            }
            let total = block["total_rows"].as_u64().unwrap_or(0) as usize;
            let columns = block["columns"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            send(
                on_event,
                AiStreamEvent::UiAction {
                    action: "show_widget".to_string(),
                    params: block.to_string(),
                },
            );
            if total > REPORT_ROW_LIMIT {
                Ok(format!(
                    "Widget rendered with only the first {} rows; the query returned more, so it is partial. Aggregate in SQL to show the full result. Columns: {}",
                    REPORT_ROW_LIMIT, columns
                ))
            } else {
                Ok(format!(
                    "Widget rendered from {} rows. Columns: {}",
                    total, columns
                ))
            }
        }

        "create_report" => {
            let title = tool_input["title"].as_str().unwrap_or("Report");
            if !tool_input["blocks"]
                .as_array()
                .is_some_and(|b| b.iter().all(|b| b.is_object()))
            {
                return Err("blocks must be an array of block objects".into());
            }
            let app_db = app.state::<AppDb>();
            let existing = tool_input["report_id"]
                .as_str()
                .and_then(|id| app_db.get_report(id).ok().flatten())
                .filter(|r| r.connection_id == connection_id);
            let id = existing
                .as_ref()
                .map_or_else(|| uuid::Uuid::new_v4().to_string(), |r| r.id.clone());
            let mut spec = tool_input.clone();
            if let Some(o) = spec.as_object_mut() {
                o.remove("report_id");
            }
            report::ensure_block_ids(&mut spec);
            let filter_values = serde_json::json!({});
            let (result, notes) =
                report::run_report(&db, connection_id, &spec, &filter_values).await;
            app_db
                .save_report(&id, connection_id, title, &spec, &filter_values, &result)
                .map_err(|e| e.to_string())?;
            send(
                on_event,
                AiStreamEvent::UiAction {
                    action: "show_report".to_string(),
                    params: serde_json::json!({"id": id, "title": title}).to_string(),
                },
            );
            Ok(format!(
                "Report \"{}\" {} (report_id: {}). Use edit_report with these block ids for follow-up changes.\n{}",
                title,
                if existing.is_some() { "rewritten" } else { "saved and opened in a new tab" },
                id,
                notes.join("\n")
            ))
        }

        "get_report" => {
            let app_db = app.state::<AppDb>();
            let Some(id) = tool_input["report_id"].as_str().filter(|s| !s.is_empty()) else {
                let list = app_db
                    .list_reports(connection_id)
                    .map_err(|e| e.to_string())?;
                if list.is_empty() {
                    return Ok("No saved reports for this connection.".into());
                }
                let lines: Vec<String> = list
                    .iter()
                    .map(|r| format!("{}  \"{}\"  (updated {})", r.id, r.title, r.updated_at))
                    .collect();
                return Ok(format!("Saved reports:\n{}", lines.join("\n")));
            };
            let report = app_db
                .get_report(id)
                .map_err(|e| e.to_string())?
                .filter(|r| r.connection_id == connection_id)
                .ok_or_else(|| format!("No report {} on this connection", id))?;
            let mut spec = report.spec.clone();
            if report::ensure_block_ids(&mut spec) {
                app_db
                    .update_report_if_unchanged(
                        &report,
                        &report.title,
                        &spec,
                        &report.filter_values,
                        &report.result,
                    )
                    .map_err(|e| e.to_string())?;
            }
            Ok(format!(
                "Report definition (block ids are what edit_report targets):\n{}\nCurrent filter values: {}",
                serde_json::to_string_pretty(&spec).unwrap_or_default(),
                report.filter_values
            ))
        }

        "edit_report" => {
            let id = tool_input["report_id"]
                .as_str()
                .ok_or("Missing report_id")?;
            let ops = tool_input["ops"]
                .as_array()
                .filter(|o| !o.is_empty())
                .ok_or("Missing ops")?;
            let app_db = app.state::<AppDb>();
            for _ in 0..REPORT_SAVE_ATTEMPTS {
                let report = app_db
                    .get_report(id)
                    .map_err(|e| e.to_string())?
                    .filter(|r| r.connection_id == connection_id)
                    .ok_or_else(|| format!("No report {} on this connection", id))?;
                let spec = report::apply_report_ops(&report.spec, ops)?;
                let title = spec["title"].as_str().unwrap_or(&report.title).to_string();
                let (result, notes) =
                    report::run_report(&db, connection_id, &spec, &report.filter_values).await;
                if !app_db
                    .update_report_if_unchanged(
                        &report,
                        &title,
                        &spec,
                        &report.filter_values,
                        &result,
                    )
                    .map_err(|e| e.to_string())?
                {
                    continue;
                }
                send(
                    on_event,
                    AiStreamEvent::UiAction {
                        action: "show_report".to_string(),
                        params: serde_json::json!({"id": id, "title": title}).to_string(),
                    },
                );
                return Ok(format!(
                    "Applied {} edit(s) to \"{}\". Blocks now:\n{}",
                    ops.len(),
                    title,
                    notes.join("\n")
                ));
            }
            Err(REPORT_BUSY.into())
        }

        "export_csv" | "export_json" => {
            let sql = tool_input["sql"].as_str().ok_or("Missing sql parameter")?;
            let format = if tool_name == "export_json" {
                "json"
            } else {
                "csv"
            };

            let (columns, all_rows) = conn.export_rows(sql).await?;
            if all_rows.is_empty() {
                return Ok("Query returned 0 rows — nothing to export.".to_string());
            }

            let (content, ext, filter_name) = if format == "json" {
                let json_rows: Vec<Value> = all_rows
                    .iter()
                    .map(|row| {
                        let mut obj = serde_json::Map::new();
                        for (i, col) in columns.iter().enumerate() {
                            obj.insert(col.clone(), Value::String(row[i].clone()));
                        }
                        Value::Object(obj)
                    })
                    .collect();
                (
                    serde_json::to_string_pretty(&json_rows).unwrap_or_default(),
                    "json",
                    "JSON",
                )
            } else {
                let mut csv = columns.join(",") + "\n";
                for row in &all_rows {
                    let line: Vec<String> = row
                        .iter()
                        .map(|v| {
                            if v.contains(',') || v.contains('"') || v.contains('\n') {
                                format!("\"{}\"", v.replace('"', "\"\""))
                            } else {
                                v.clone()
                            }
                        })
                        .collect();
                    csv.push_str(&line.join(","));
                    csv.push('\n');
                }
                (csv, "csv", "CSV")
            };

            use tauri_plugin_dialog::DialogExt;
            let file_path = app
                .dialog()
                .file()
                .set_title(format!("Export as {}", filter_name))
                .add_filter(filter_name, &[ext])
                .set_file_name(format!("export.{}", ext))
                .blocking_save_file();

            match file_path {
                Some(path) => {
                    std::fs::write(path.as_path().unwrap(), &content).map_err(|e| e.to_string())?;
                    Ok(format!(
                        "Exported {} rows as {} ({} bytes)",
                        all_rows.len(),
                        filter_name,
                        content.len()
                    ))
                }
                None => Ok("Export cancelled by user".to_string()),
            }
        }

        "list_databases" => {
            let mut out = String::from("Databases:\n");
            for name in conn.get_databases().await? {
                out.push_str(&format!("  {}\n", name));
            }
            Ok(out)
        }

        "list_schemas" => conn.list_schemas_text().await,

        "list_tables" => {
            let schema = tool_input["schema"].as_str().unwrap_or("public");
            conn.list_tables_text(schema).await
        }

        "describe_table" => {
            let schema = tool_input["schema"].as_str().unwrap_or("public");
            let table = tool_input["table"]
                .as_str()
                .ok_or("Missing table parameter")?;
            conn.describe_table_text(schema, table).await
        }

        "run_readonly_query" => {
            let sql = tool_input["sql"].as_str().ok_or("Missing sql parameter")?;
            conn.readonly_query_text(sql).await
        }

        "explain_query" => {
            let sql = tool_input["sql"].as_str().ok_or("Missing sql parameter")?;
            conn.explain_text(sql).await
        }

        _ => Err(format!("Unknown tool: {}", tool_name)),
    }
}

pub(crate) fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &s[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_shapes_share_names() {
        let finish = [Toolset::Generate, Toolset::Filter].map(|t| &t.finish().unwrap().tool);
        for t in TOOLS.iter().chain(finish) {
            assert!(t.schema().is_object(), "{}", t.name);
            assert_eq!(t.to_openai()["type"], "function");
            assert_eq!(t.to_openai()["function"]["name"], t.name);
            assert_eq!(t.to_openai()["function"]["parameters"], t.schema());
            assert_eq!(t.spec().name, t.name);
        }
        assert_eq!(TOOLS.len(), 22);
        let names = |s: Toolset| s.tools().map(|t| t.name).collect::<Vec<_>>();
        assert_eq!(names(Toolset::Full).len(), TOOLS.len());
        assert_eq!(
            names(Toolset::Generate),
            [
                "run_readonly_query",
                "list_schemas",
                "list_tables",
                "describe_table"
            ]
        );
        assert_eq!(names(Toolset::Generate), names(Toolset::Filter));
        assert!(!Toolset::Filter.allows("run_sql"));
        assert_eq!(
            Toolset::Filter.allowed()[0],
            "mcp__selekt__run_readonly_query"
        );
    }
}
