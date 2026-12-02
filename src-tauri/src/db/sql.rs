use super::DbKind;

pub fn quote_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

pub fn escape_literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

pub(super) fn escape_conn_value(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }
    if s.contains(|c: char| c == ' ' || c == '\'' || c == '\\' || c == '=' || c == '#') {
        format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
    } else {
        s.to_string()
    }
}

/// Postgres compares `col::text` so a string literal matches any column type;
/// SQLite's type affinity handles that without a cast.
pub(super) fn build_pk_where(
    kind: DbKind,
    pk_cols: &[String],
    pk_vals: &[Option<String>],
) -> Result<String, String> {
    if pk_cols.len() != pk_vals.len() {
        return Err("PK column/value count mismatch".to_string());
    }
    let cast = match kind {
        DbKind::Postgres => "::text",
        DbKind::Sqlite => "",
    };
    let parts: Vec<String> = pk_cols
        .iter()
        .zip(pk_vals.iter())
        .map(|(col, val)| match val {
            Some(v) => format!("{}{} = {}", quote_ident(col), cast, escape_literal(v)),
            None => format!("{} IS NULL", quote_ident(col)),
        })
        .collect();
    Ok(parts.join(" AND "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(quote_ident(r#"a"b"#), r#""a""b""#);
        assert_eq!(escape_literal("it's"), "'it''s'");
        assert_eq!(escape_conn_value(""), "''");
        assert_eq!(escape_conn_value("plain"), "plain");
        assert_eq!(escape_conn_value(r"p w'\"), r"'p w\'\\'");
        let cols = ["id".to_string(), "k".to_string()];
        let vals = [Some("1".to_string()), None];
        assert_eq!(
            build_pk_where(DbKind::Postgres, &cols, &vals).unwrap(),
            r#""id"::text = '1' AND "k" IS NULL"#
        );
        assert_eq!(
            build_pk_where(DbKind::Sqlite, &cols, &vals).unwrap(),
            r#""id" = '1' AND "k" IS NULL"#
        );
        assert!(build_pk_where(DbKind::Sqlite, &cols, &vals[..1]).is_err());
    }
}
