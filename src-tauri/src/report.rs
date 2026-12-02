use crate::db::SharedDbManager;

// simplify: every data block keeps at most this many rows; raise it or add paging if reports need full exports.
pub const REPORT_ROW_LIMIT: usize = 2000;

/// Report writes are compare-and-swap; on a concurrent change the run is redone on the fresh report.
pub const REPORT_SAVE_ATTEMPTS: usize = 3;
pub const REPORT_BUSY: &str = "The report changed while it was running; try again";

/// Render a filter value as a SQL literal: numbers are validated, everything else is quoted, empty is NULL.
fn filter_literal(filter_type: &str, value: &serde_json::Value) -> String {
    let s = match value {
        serde_json::Value::Null => return "NULL".into(),
        serde_json::Value::String(s) => s.trim().to_string(),
        other => other.to_string(),
    };
    if s.is_empty() {
        return "NULL".into();
    }
    if filter_type == "number" {
        return s
            .parse::<f64>()
            .map(|n| n.to_string())
            .unwrap_or_else(|_| "NULL".into());
    }
    format!("'{}'", s.replace('\'', "''"))
}

/// Replace `{{name}}` placeholders with literals; unknown names are left untouched.
fn apply_filters(sql: &str, literals: &std::collections::HashMap<String, String>) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut rest = sql;
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start + 2..].find("}}") else {
            break;
        };
        let end = start + 4 + len;
        out.push_str(&rest[..start]);
        match literals.get(rest[start + 2..start + 2 + len].trim()) {
            Some(lit) => out.push_str(lit),
            None => out.push_str(&rest[start..end]),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

// No 0/o/1/l/i, so ids survive being read back and retyped by a model.
const BLOCK_ID_ALPHABET: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";
const BLOCK_ID_LEN: usize = 6;

fn is_block_id(id: &str) -> bool {
    id.len() == BLOCK_ID_LEN && id.bytes().all(|c| BLOCK_ID_ALPHABET.contains(&c))
}

fn new_block_id() -> String {
    uuid::Uuid::new_v4().as_bytes()[..BLOCK_ID_LEN]
        .iter()
        .map(|b| BLOCK_ID_ALPHABET[*b as usize % BLOCK_ID_ALPHABET.len()] as char)
        .collect()
}

/// Give every block a unique random id. Random rather than sequential so a mistyped id
/// fails loudly instead of hitting a neighbouring block. Ids not in the server format
/// (model-invented or legacy) are replaced. Returns true if anything changed.
pub fn ensure_block_ids(spec: &mut serde_json::Value) -> bool {
    let Some(blocks) = spec["blocks"].as_array_mut() else {
        return false;
    };
    let mut used = std::collections::HashSet::new();
    let mut missing = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        match b["id"].as_str().filter(|id| is_block_id(id)) {
            Some(id) if used.insert(id.to_string()) => {}
            _ => missing.push(i),
        }
    }
    for &i in &missing {
        let id = std::iter::repeat_with(new_block_id)
            .find(|id| !used.contains(id))
            .unwrap();
        used.insert(id.clone());
        blocks[i]["id"] = id.into();
    }
    !missing.is_empty()
}

fn find_block(blocks: &[serde_json::Value], id: &serde_json::Value) -> Result<usize, String> {
    let id = id.as_str().ok_or("missing block id")?;
    blocks
        .iter()
        .position(|b| b["id"] == id)
        .ok_or_else(|| format!("no block with id {}", id))
}

/// Insertion point for add/move: after/before a block id, else the end.
fn block_slot(blocks: &[serde_json::Value], op: &serde_json::Value) -> Result<usize, String> {
    if !op["after"].is_null() {
        Ok(find_block(blocks, &op["after"])? + 1)
    } else if !op["before"].is_null() {
        find_block(blocks, &op["before"])
    } else {
        Ok(blocks.len())
    }
}

/// Apply edit_report ops in order. All-or-nothing: any failing op leaves the spec untouched.
pub fn apply_report_ops(
    spec: &serde_json::Value,
    ops: &[serde_json::Value],
) -> Result<serde_json::Value, String> {
    let mut spec = spec.clone();
    ensure_block_ids(&mut spec);
    for (i, op) in ops.iter().enumerate() {
        let name = op["op"].as_str().unwrap_or("");
        let fail = |e: String| format!("op {} ({}): {}", i, name, e);
        match name {
            "set_title" => {
                spec["title"] = op["title"]
                    .as_str()
                    .ok_or_else(|| fail("missing title".into()))?
                    .into();
            }
            "set_filters" => {
                if !op["filters"].is_array() {
                    return Err(fail("filters must be an array".into()));
                }
                spec["filters"] = op["filters"].clone();
            }
            _ => {
                if !spec["blocks"].is_array() {
                    spec["blocks"] = serde_json::json!([]);
                }
                let blocks = spec["blocks"].as_array_mut().unwrap();
                match name {
                    "update" => {
                        let idx = find_block(blocks, &op["id"]).map_err(fail)?;
                        let changes = op["block"].as_object().ok_or_else(|| fail("block must be an object".into()))?;
                        let target = blocks[idx].as_object_mut().unwrap();
                        for (k, v) in changes {
                            if k == "id" {
                                continue;
                            }
                            if v.is_null() {
                                target.remove(k);
                            } else {
                                target.insert(k.clone(), v.clone());
                            }
                        }
                    }
                    "replace" => {
                        let idx = find_block(blocks, &op["id"]).map_err(fail)?;
                        if !op["block"].is_object() {
                            return Err(fail("block must be an object".into()));
                        }
                        let id = blocks[idx]["id"].clone();
                        blocks[idx] = op["block"].clone();
                        blocks[idx]["id"] = id;
                    }
                    "add" => {
                        if !op["block"].is_object() {
                            return Err(fail("block must be an object".into()));
                        }
                        let at = block_slot(blocks, op).map_err(fail)?;
                        blocks.insert(at, op["block"].clone());
                    }
                    "remove" => {
                        let idx = find_block(blocks, &op["id"]).map_err(fail)?;
                        blocks.remove(idx);
                    }
                    "move" => {
                        let idx = find_block(blocks, &op["id"]).map_err(fail)?;
                        let b = blocks.remove(idx);
                        match block_slot(blocks, op) {
                            Ok(at) => blocks.insert(at, b),
                            Err(e) => return Err(fail(e)),
                        }
                    }
                    _ => return Err(fail("unknown op; use update, replace, add, remove, move, set_title, set_filters".into())),
                }
            }
        }
        ensure_block_ids(&mut spec);
    }
    Ok(spec)
}

/// Run every query in a report spec. Returns the stored result plus one note per block for the agent.
pub async fn run_report(
    db: &SharedDbManager,
    connection_id: &str,
    spec: &serde_json::Value,
    filter_values: &serde_json::Value,
) -> (serde_json::Value, Vec<String>) {
    let mut notes = Vec::new();
    let mut literals = std::collections::HashMap::new();
    let mut filters = Vec::new();
    for f in spec["filters"].as_array().into_iter().flatten() {
        let name = f["name"].as_str().unwrap_or_default();
        let value = filter_values.get(name).unwrap_or(&f["default"]);
        literals.insert(
            name.to_string(),
            filter_literal(f["type"].as_str().unwrap_or("text"), value),
        );
        let mut resolved = f.clone();
        if let Some(sql) = f["options_sql"].as_str() {
            match crate::db::query_readonly(db, connection_id, sql, REPORT_ROW_LIMIT).await {
                Ok((_, rows)) => {
                    resolved["options"] = rows
                        .into_iter()
                        .filter_map(|r| r.into_iter().next().flatten())
                        .collect();
                }
                Err(e) => notes.push(format!("filter {}: options_sql error: {}", name, e)),
            }
        }
        filters.push(resolved);
    }

    let mut blocks = Vec::new();
    for b in spec["blocks"].as_array().into_iter().flatten() {
        let mut out = b.clone();
        let kind = b["type"].as_str().unwrap_or("markdown");
        let label = match b["title"].as_str().filter(|t| !t.is_empty()) {
            Some(t) => format!("{} {} \"{}\"", b["id"].as_str().unwrap_or("?"), kind, t),
            None => format!("{} {}", b["id"].as_str().unwrap_or("?"), kind),
        };
        if kind == "markdown" {
            let text = b["text"].as_str().unwrap_or("");
            notes.push(format!(
                "{}: {}",
                label,
                crate::ai::tools::truncate_utf8(&text.replace('\n', " "), 60)
            ));
        }
        if let Some(sql) = b["sql"].as_str().filter(|_| kind != "markdown") {
            match crate::db::query_readonly(
                db,
                connection_id,
                &apply_filters(sql, &literals),
                REPORT_ROW_LIMIT + 1,
            )
            .await
            {
                Ok((columns, mut rows)) => {
                    let count = if rows.len() > REPORT_ROW_LIMIT {
                        format!("{}+", REPORT_ROW_LIMIT)
                    } else {
                        rows.len().to_string()
                    };
                    notes.push(format!(
                        "{}: {} rows, columns: {}",
                        label,
                        count,
                        columns.join(", ")
                    ));
                    out["total_rows"] = rows.len().into();
                    rows.truncate(REPORT_ROW_LIMIT);
                    out["columns"] = columns.into();
                    out["rows"] = serde_json::to_value(rows).unwrap_or_default();
                }
                Err(e) => {
                    notes.push(format!("{}: ERROR {}", label, e));
                    out["error"] = e.into();
                }
            }
        }
        blocks.push(out);
    }

    let result = serde_json::json!({
        "blocks": blocks,
        "filters": filters,
        "refreshed_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    });
    (result, notes)
}

#[cfg(test)]
mod tests {
    use super::{apply_filters, filter_literal};
    use std::collections::HashMap;

    #[test]
    fn block_ids_are_random_and_stable() {
        use super::{ensure_block_ids, is_block_id};
        let mut spec = serde_json::json!({"blocks": [
            {"type": "kpi"}, {"id": "b1", "type": "chart"}, {"id": "k7q2xf", "type": "table"}, {"id": "k7q2xf", "type": "map"}
        ]});
        assert!(ensure_block_ids(&mut spec));
        let ids: Vec<String> = spec["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["id"].as_str().unwrap().to_string())
            .collect();
        assert!(ids.iter().all(|id| is_block_id(id)), "{ids:?}");
        assert_eq!(ids[2], "k7q2xf");
        assert_eq!(
            ids.iter().collect::<std::collections::HashSet<_>>().len(),
            4
        );
        assert!(!ensure_block_ids(&mut spec));
    }

    #[test]
    fn report_ops_target_blocks_by_id() {
        use super::{apply_report_ops, is_block_id};
        let spec = serde_json::json!({"title": "T", "blocks": [
            {"id": "aaaaaa", "type": "kpi", "title": "Revenue", "sql": "a"},
            {"id": "bbbbbb", "type": "chart", "title": "Trend", "sql": "b", "stacked": true},
            {"id": "cccccc", "type": "table", "sql": "c"}
        ]});
        let ops = serde_json::json!([
            {"op": "update", "id": "bbbbbb", "block": {"title": "Weekly trend", "stacked": null, "id": "zzz"}},
            {"op": "add", "after": "aaaaaa", "block": {"id": "b2", "type": "markdown", "text": "hi"}},
            {"op": "move", "id": "cccccc", "before": "aaaaaa"},
            {"op": "remove", "id": "aaaaaa"},
            {"op": "set_title", "title": "New"}
        ]);
        let out = apply_report_ops(&spec, ops.as_array().unwrap()).unwrap();
        let blocks = out["blocks"].as_array().unwrap();
        let ids: Vec<&str> = blocks.iter().map(|b| b["id"].as_str().unwrap()).collect();
        assert_eq!((ids[0], ids[2]), ("cccccc", "bbbbbb"));
        assert!(
            is_block_id(ids[1]) && ids[1] != "b2",
            "added block gets a server id, got {}",
            ids[1]
        );
        assert_eq!(blocks[2]["title"], "Weekly trend");
        assert!(blocks[2].get("stacked").is_none());
        assert_eq!(blocks[1]["text"], "hi");
        assert_eq!(out["title"], "New");

        let typo =
            serde_json::json!([{"op": "remove", "id": "bbbbbb"}, {"op": "remove", "id": "aaaaab"}]);
        let err = apply_report_ops(&spec, typo.as_array().unwrap()).unwrap_err();
        assert!(
            err.contains("op 1 (remove)") && err.contains("aaaaab"),
            "{err}"
        );
    }

    #[test]
    fn filters_become_escaped_literals() {
        let mut lits = HashMap::new();
        lits.insert(
            "region".to_string(),
            filter_literal("select", &serde_json::json!("O'Hare")),
        );
        lits.insert(
            "min".to_string(),
            filter_literal("number", &serde_json::json!("5; DROP TABLE x")),
        );
        lits.insert(
            "start".to_string(),
            filter_literal("date", &serde_json::json!("")),
        );
        assert_eq!(
            apply_filters(
                "WHERE r = {{ region }} AND n > {{min}} AND d >= {{start}} AND {{other}}",
                &lits
            ),
            "WHERE r = 'O''Hare' AND n > NULL AND d >= NULL AND {{other}}"
        );
        assert_eq!(filter_literal("number", &serde_json::json!(42)), "42");
    }
}
