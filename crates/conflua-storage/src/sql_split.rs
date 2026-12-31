/// Split a SQL script into individual executable statements.
///
/// Handles single-quoted strings (`''` escaped), double-quoted identifiers (`""` escaped),
/// `--` line comments, `/* ... */` block comments, and PostgreSQL `$tag$...$tag$` blocks.
pub fn split_sql_statements(sql: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let bytes = sql.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut in_single = false;
    let mut in_double = false;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let mut dollar_tag: Option<&str> = None;

    while i < len {
        let ch = sql[i..].chars().next().expect("valid char boundary");
        let ch_len = ch.len_utf8();

        if in_line_comment {
            current.push(ch);
            i += ch_len;
            if ch == '\n' {
                in_line_comment = false;
            }
            continue;
        }

        if in_block_comment {
            current.push(ch);
            i += ch_len;
            if ch == '*' && i < len && bytes[i] == b'/' {
                current.push('/');
                i += 1;
                in_block_comment = false;
            }
            continue;
        }

        if let Some(tag) = dollar_tag {
            if sql[i..].starts_with(tag) {
                current.push_str(tag);
                i += tag.len();
                dollar_tag = None;
            } else {
                current.push(ch);
                i += ch_len;
            }
            continue;
        }

        if in_single {
            current.push(ch);
            i += ch_len;
            if ch == '\'' {
                if i < len && bytes[i] == b'\'' {
                    current.push('\'');
                    i += 1;
                } else {
                    in_single = false;
                }
            }
            continue;
        }

        if in_double {
            current.push(ch);
            i += ch_len;
            if ch == '"' {
                if i < len && bytes[i] == b'"' {
                    current.push('"');
                    i += 1;
                } else {
                    in_double = false;
                }
            }
            continue;
        }

        // Start of comments
        if ch == '-' && i + 1 < len && bytes[i + 1] == b'-' {
            in_line_comment = true;
            current.push_str("--");
            i += 2;
            continue;
        }
        if ch == '/' && i + 1 < len && bytes[i + 1] == b'*' {
            in_block_comment = true;
            current.push_str("/*");
            i += 2;
            continue;
        }

        // Start of quotes
        if ch == '\'' {
            in_single = true;
            current.push(ch);
            i += ch_len;
            continue;
        }
        if ch == '"' {
            in_double = true;
            current.push(ch);
            i += ch_len;
            continue;
        }

        // Possible PostgreSQL dollar-quoted tag: $...$
        if ch == '$' {
            if let Some(end_offset) = sql[i + 1..].find('$') {
                let candidate = &sql[i + 1..i + 1 + end_offset];
                if candidate.is_empty()
                    || candidate
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    let full_tag = &sql[i..=i + 1 + end_offset];
                    dollar_tag = Some(full_tag);
                    current.push_str(full_tag);
                    i += full_tag.len();
                    continue;
                }
            }
        }

        if ch == ';' {
            if has_sql_code(&current) {
                statements.push(current.trim().to_string());
            }
            current.clear();
            i += 1;
            continue;
        }

        current.push(ch);
        i += ch_len;
    }

    if has_sql_code(&current) {
        statements.push(current.trim().to_string());
    }

    statements
}

fn has_sql_code(fragment: &str) -> bool {
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let bytes = fragment.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
            continue;
        }
        if in_block_comment {
            if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            in_block_comment = true;
            i += 2;
            continue;
        }
        if !b.is_ascii_whitespace() {
            return true;
        }
        i += 1;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_basic_statements_and_skips_comment_only_tail() {
        let sql = "ALTER TABLE tasks ADD COLUMN started_at TEXT;\nALTER TABLE tasks ADD COLUMN finished_at TEXT;\n-- trailing comment\n";
        let stmts = split_sql_statements(sql);
        assert_eq!(stmts.len(), 2);
        assert_eq!(stmts[0], "ALTER TABLE tasks ADD COLUMN started_at TEXT");
        assert_eq!(stmts[1], "ALTER TABLE tasks ADD COLUMN finished_at TEXT");
    }

    #[test]
    fn respects_semicolons_inside_quotes_and_comments() {
        let sql = "INSERT INTO t VALUES ('a;b', 'it''s;ok'); -- x;y\nSELECT 1;";
        let stmts = split_sql_statements(sql);
        assert_eq!(stmts.len(), 2);
        assert_eq!(stmts[0], "INSERT INTO t VALUES ('a;b', 'it''s;ok')");
        assert_eq!(stmts[1], "-- x;y\nSELECT 1");
    }

    #[test]
    fn respects_dollar_quoted_blocks() {
        let sql = "DO $$ BEGIN PERFORM 1; END $$; SELECT 2;";
        let stmts = split_sql_statements(sql);
        assert_eq!(stmts.len(), 2);
        assert_eq!(stmts[0], "DO $$ BEGIN PERFORM 1; END $$");
        assert_eq!(stmts[1], "SELECT 2");
    }
}
