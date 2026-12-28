//! Local JQL subset for resolved rows. Project scope applies outside the expression.
use crate::jira::{Issue, scoped};
use chrono::NaiveDate;

enum Expr {
    Any(Vec<Expr>),
    All(Vec<Expr>),
    Label(String, bool),
    Created(NaiveDate),
    Kind(String),
    // The history endpoint already selects the given project and resolved issues.
    History,
}

impl Expr {
    fn matches(&self, issue: &Issue) -> bool {
        match self {
            Self::Any(items) => items.iter().any(|e| e.matches(issue)),
            Self::All(items) => items.iter().all(|e| e.matches(issue)),
            Self::History => true,
            Self::Kind(kind) => &issue.issue_type == kind,
            Self::Created(date) => issue.created.date_naive() >= *date,
            Self::Label(label, include) => {
                issue.fields["labels"].as_array().is_some_and(|labels| {
                    !labels.is_empty()
                        && labels.iter().any(|s| s.as_str() == Some(label)) == *include
                })
            }
        }
    }
}

pub(crate) struct Filter<'a> {
    project: &'a str,
    expr: Expr,
}

impl Filter<'_> {
    pub fn matches(&self, issue: &Issue) -> bool {
        scoped(self.project, &issue.key) && self.expr.matches(issue)
    }
}

const INVALID: &str = "Unsupported JQL. Combine supported conditions with AND, OR and parentheses.";

pub fn parse<'a>(input: &str, project: &'a str) -> Result<Filter<'a>, String> {
    if input.len() > 1024 {
        return Err("JQL exceeds 1024 bytes".into());
    }
    let mut parser = Parser {
        tail: input.trim(),
        project,
    };
    let expr = if parser.tail.is_empty() {
        Expr::History
    } else {
        parser.disjunction(0)?
    };
    if !parser.tail.is_empty() {
        return Err(INVALID.into());
    }
    Ok(Filter { project, expr })
}

struct Parser<'a> {
    tail: &'a str,
    project: &'a str,
}

impl<'a> Parser<'a> {
    fn take(&mut self, token: &str) -> bool {
        let Some(rest) = self.tail.strip_prefix(token) else {
            return false;
        };
        self.tail = rest.trim_start();
        true
    }

    fn keyword(&mut self, word: &str) -> bool {
        let part = self
            .tail
            .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')'))
            .next()
            .unwrap_or("");
        part.eq_ignore_ascii_case(word) && self.take(part)
    }

    fn disjunction(&mut self, depth: usize) -> Result<Expr, String> {
        let mut terms = vec![self.conjunction(depth)?];
        while self.keyword("or") {
            terms.push(self.conjunction(depth)?);
        }
        Ok(Expr::Any(terms))
    }

    fn conjunction(&mut self, depth: usize) -> Result<Expr, String> {
        let mut terms = vec![self.atom(depth)?];
        while self.keyword("and") {
            terms.push(self.atom(depth)?);
        }
        Ok(Expr::All(terms))
    }

    fn atom(&mut self, depth: usize) -> Result<Expr, String> {
        if self.take("(") {
            if depth >= 16 {
                return Err("JQL exceeds 16 levels of parentheses".into());
            }
            let expr = self.disjunction(depth + 1)?;
            if !self.take(")") {
                return Err("Missing closing parenthesis in JQL".into());
            }
            return Ok(expr);
        }
        if self.keyword("resolution") {
            if self.keyword("is") && self.keyword("not") && self.keyword("empty") {
                return Ok(Expr::History);
            }
            return Err("JQL supports only resolution IS NOT EMPTY".into());
        }
        let n = self
            .tail
            .bytes()
            .take_while(u8::is_ascii_alphabetic)
            .count();
        let name = self.tail[..n].to_ascii_lowercase();
        self.tail = self.tail[n..].trim_start();
        let op = ["!=", ">=", "="]
            .into_iter()
            .find(|op| self.take(op))
            .ok_or(INVALID)?;
        let value = self.value()?;
        match (name.as_str(), op) {
            ("project", "=") if value.eq_ignore_ascii_case(self.project) => Ok(Expr::History),
            ("project", "=") => Err("JQL must reference only the selected project".into()),
            ("issuetype", "=") => Ok(Expr::Kind(value.into())),
            ("labels", "=" | "!=") => Ok(Expr::Label(value.into(), op == "=")),
            ("created", ">=") => NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .map(Expr::Created)
                .map_err(|_| "Expected a valid JQL date (YYYY-MM-DD)".into()),
            _ => Err(INVALID.into()),
        }
    }

    fn value(&mut self) -> Result<&'a str, String> {
        let token = self
            .tail
            .split(|c: char| c.is_whitespace() || c == ')')
            .next()
            .ok_or(INVALID)?;
        let value = token
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(token);
        if value.is_empty()
            || !value
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err(INVALID.into());
        }
        self.tail = self.tail[token.len()..].trim_start();
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filter_cannot_expand_or_inject() {
        let mut row = Issue {
            key: "OPS-1".into(),
            issue_type: "Incident".into(),
            created: "2025-01-03T00:00:00Z".parse().unwrap(),
            fields: serde_json::json!({"labels":["priority"]}),
        };
        for good in [
            "",
            "labels=priority",
            "resolution IS NOT EMPTY and project = OPS AND created >= \"2025-01-03\"",
            "issuetype = Incident",
            "labels=priority OR labels=other AND issuetype=Task",
            "(labels=priority oR labels=low) AnD(project=ops AND resolution IS NOT EMPTY)",
            "labels=other AND labels=priority OR (created>=2025-01-03)",
        ] {
            assert!(parse(good, "OPS").unwrap().matches(&row))
        }
        for other in [
            "(labels=priority OR labels=other) AND issuetype=Task",
            "labels != priority",
            "created>=2025-01-04",
        ] {
            assert!(!parse(other, "OPS").unwrap().matches(&row))
        }
        for bad in [
            "project=OPS OR project=LAB",
            "project=LAB",
            "labels=priority OR (labels=none AND (project=LAB))",
            "labels=a OR",
            "(labels=a AND )",
            "(labels=a",
            "labels=b)",
            "()",
            "labels=a OR OR labels=b",
            "labels=a AND",
            "created >= 2025-02-31",
            "resolution IS EMPTY",
            "labels = \"a",
            "project = OPS;",
            "author=admin",
        ] {
            assert!(parse(bad, "OPS").is_err())
        }
        let nested = |n| format!("{}labels=priority{}", "(".repeat(n), ")".repeat(n));
        assert!(parse(&nested(16), "OPS").is_ok());
        assert!(parse(&nested(17), "OPS").is_err());
        assert!(parse(&" ".repeat(1025), "OPS").is_err());
        row.key = "LAB-1".into();
        for jql in ["", "labels=priority", "project=OPS OR labels=priority"] {
            assert!(!parse(jql, "OPS").unwrap().matches(&row));
        }
    }
}
