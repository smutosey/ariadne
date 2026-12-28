//! Rolling UTC intake cohorts. Only visible issues contribute, including in the queue.
use super::*;
use chrono::{DateTime, Days, NaiveDate, Utc};
use std::collections::BTreeMap;

const DB: &str = "database unavailable";

fn rate(n: u64, d: u64) -> Option<f64> {
    (d != 0).then(|| n as f64 / d as f64)
}

#[derive(Default, serde::Serialize)]
struct Counts {
    total: u64,
    completed: u64,
    suggest: u64,
    review: u64,
    failed: u64,
    applied: u64,
    dispatched: u64,
    commented: u64,
    corrections: u64,
    confirmed: u64,
    correct: u64,
    routing_errors: u64,
}

impl Counts {
    fn record(&mut self, item: &Value, corrected: bool) {
        self.total += 1;
        self.failed += u64::from(item["state"] == "failed");
        if item["state"] != "completed" {
            return;
        }
        self.completed += 1;
        self.suggest += u64::from(item["decision"] == "suggest");
        self.review += u64::from(item["decision"] == "review");
        self.corrections += u64::from(corrected);
        self.confirmed += u64::from(item["actual"].is_string());
        self.correct += u64::from(item["actual"].is_string() && item["actual"] == item["route"]);
        let outcome = &item["outcome"];
        if outcome["status"] == "applied" {
            self.applied += 1;
            self.dispatched += u64::from(outcome["transition"] == "dispatch");
            self.commented += u64::from(outcome["commented"] == true);
        }
        self.routing_errors += u64::from(matches!(
            outcome["reason"].as_str(),
            Some("uncertain" | "conflict")
        ));
    }

    fn value(&self) -> Value {
        let mut v = json!(self);
        // Abstentions are part of confirmed volume but cannot count as correct routes.
        v["accuracy"] = json!(rate(self.correct, self.confirmed));
        v["coverage"] = json!(rate(self.suggest, self.completed));
        v["automation_rate"] = json!(rate(self.applied, self.completed));
        v
    }
}

#[derive(Default, serde::Serialize)]
struct Route {
    predicted: u64,
    previous: u64,
    actual: u64,
    confirmed_predictions: u64,
    correct: u64,
}
impl Route {
    fn value(&self, id: &str) -> Value {
        let mut row = json!(self);
        row["id"] = json!(id);
        row["precision"] = json!(rate(self.correct, self.confirmed_predictions));
        row["recall"] = json!(rate(self.correct, self.actual));
        row["f1"] = json!(rate(
            2 * self.correct,
            self.confirmed_predictions + self.actual
        ));
        row
    }
}

#[derive(Default)]
struct InputShape {
    samples: u64,
    chars: u64,
    empty: u64,
}
impl InputShape {
    fn add(&mut self, value: &Value) {
        if let (Some(chars), Some(empty)) = (
            value["summary_chars"].as_u64(),
            value["empty_description"].as_bool(),
        ) {
            self.samples += 1;
            self.chars += chars;
            self.empty += u64::from(empty);
        }
    }
    fn value(&self) -> Value {
        json!({"samples":self.samples,"mean_summary_chars":rate(self.chars,self.samples),"empty_description_rate":rate(self.empty,self.samples)})
    }
}
type Version = (Option<String>, Option<String>);
struct Window {
    from: NaiveDate,
    to: NaiveDate,
    daily: BTreeMap<NaiveDate, Counts>,
    versions: BTreeMap<Version, Counts>,
    routes: BTreeMap<String, Route>,
    matrix: BTreeMap<(String, Option<String>), u64>,
    current_input: InputShape,
    previous_input: InputShape,
    summary: Counts,
    feedback: BTreeMap<String, u64>,
    queue: BTreeMap<String, u64>,
}

impl Window {
    fn new(today: NaiveDate, days: u32) -> Result<Self, Error> {
        if !(1..=90).contains(&days) {
            return Err("Expected 1 to 90 UTC days".into());
        }
        let from = today - Days::new(u64::from(days - 1));
        Ok(Self {
            from,
            to: today,
            daily: from
                .iter_days()
                .take(days as usize)
                .map(|d| (d, Counts::default()))
                .collect(),
            versions: BTreeMap::new(),
            routes: BTreeMap::new(),
            matrix: BTreeMap::new(),
            current_input: InputShape::default(),
            previous_input: InputShape::default(),
            summary: Counts::default(),
            feedback: ["accepted", "pending", "rejected"]
                .map(|k| (k.into(), 0))
                .into(),
            queue: ["pending", "running", "retrying", "failed"]
                .map(|k| (k.into(), 0))
                .into(),
        })
    }
    fn previous_start(&self) -> NaiveDate {
        self.from - Days::new(self.daily.len() as u64)
    }

    fn record(&mut self, date: NaiveDate, completed: Option<DateTime<Utc>>, mut item: Value) {
        if let Some(q) = item["state"]
            .as_str()
            .and_then(|state| self.queue.get_mut(state))
        {
            *q += 1
        }
        let predicted = item["route"].as_str().map(str::to_string);
        if date < self.from {
            if date >= self.previous_start() {
                self.previous_input.add(&item["input"])
            }
            if date >= self.previous_start()
                && let Some(id) = predicted
            {
                self.routes.entry(id).or_default().previous += 1;
            }
            return;
        }
        let Some(day) = self.daily.get_mut(&date) else {
            return;
        };
        self.current_input.add(&item["input"]);
        let mut corrected = false;
        let mut manual_route = false;
        for edit in item["history"].as_array().into_iter().flatten() {
            if edit["source"] == "feedback"
                && let Some(n) = edit["status"]
                    .as_str()
                    .and_then(|status| self.feedback.get_mut(status))
            {
                *n += 1;
            }
            if edit["at"]
                .as_str()
                .and_then(|s| s.parse::<DateTime<Utc>>().ok())
                .zip(completed)
                .is_none_or(|(at, end)| at < end)
            {
                continue;
            }
            if edit["source"] == "jira"
                && edit["route"] != edit["previous"]
                && edit["version"]
                    .as_i64()
                    .zip(item["source_version"].as_i64())
                    .is_some_and(|(version, source)| version > source)
            {
                manual_route = true;
                corrected = true;
            }
            if edit["source"] == "feedback" && edit["status"] == "accepted" {
                corrected = true;
            }
        }
        // A user closing an automatically filled ticket without changing its
        // route does not independently confirm the model's classification.
        if item["source"] == "resolved"
            && !manual_route
            && item["outcome"]["fields"]
                .as_array()
                .is_some_and(|f| !f.is_empty())
        {
            item["actual"] = Value::Null;
        }
        self.summary.record(&item, corrected);
        day.record(&item, corrected);
        if item["state"] != "completed" {
            return;
        }
        let version = if matches!(
            item["reason"].as_str(),
            Some("model_match" | "model_review")
        ) {
            (
                item["model"].as_str().map(str::to_string),
                item["artifact"].as_str().map(str::to_string),
            )
        } else {
            (None, None)
        };
        self.versions
            .entry(version)
            .or_default()
            .record(&item, corrected);
        if let Some(id) = &predicted {
            let r = self.routes.entry(id.clone()).or_default();
            r.predicted += 1;
            r.confirmed_predictions += u64::from(item["actual"].is_string());
            r.correct += u64::from(item["actual"] == *id);
        }
        if let Some(actual) = item["actual"].as_str() {
            self.routes.entry(actual.into()).or_default().actual += 1;
            *self.matrix.entry((actual.into(), predicted)).or_default() += 1;
        }
    }

    fn finish(self) -> Value {
        let daily: Vec<_> = self
            .daily
            .into_iter()
            .map(|(date, c)| {
                let mut v = c.value();
                v["date"] = json!(date);
                v
            })
            .collect();
        let versions: Vec<_> = self
            .versions
            .into_iter()
            .map(|((model, artifact), c)| {
                let mut v = c.value();
                v["model"] = json!(model);
                v["artifact"] = json!(artifact);
                v
            })
            .collect();
        let routes: Vec<_> = self.routes.iter().map(|(id, r)| r.value(id)).collect();
        let matrix:Vec<_>=self.matrix.into_iter().map(|((actual,predicted),count)|{
            json!({"actual":actual,"predicted":predicted,"count":count})
        }).collect();
        json!({"days":daily.len(),"from":self.from,"to":self.to,"summary":self.summary.value(),
        "input":{"current":self.current_input.value(),"previous":self.previous_input.value()},
        "daily":daily,"versions":versions,"routes":routes,"matrix":matrix,"feedback":self.feedback,"queue":self.queue})
    }
}

/// Both dates inclusive. Feedback and outcomes are attributed to the intake date.
/// Only the outstanding queue ignores the chosen time window.
pub(super) async fn report(a: &App, key: &str, days: u32) -> Result<Value, Error> {
    let mut window = Window::new(Utc::now().date_naive(), days)?;
    let evidence = processing::Evidence::load(a, key).await?;
    let since = window
        .previous_start()
        .and_time(chrono::NaiveTime::MIN)
        .and_utc();
    let rows=a.db.client.query(
    "SELECT issue_id,received_at,completed_at,route_catalog,jsonb_build_object(
        'decision',result->'decision','reason',result->'reason','route',result->'route',
        'source_version',result->'source_version','model',result->'model','artifact',result->'artifact',
        'input',input_shape,'outcome',routing_outcome,
        'state',CASE WHEN result IS NOT NULL THEN 'completed' WHEN failed_at IS NOT NULL THEN 'failed'
          WHEN retry_at IS NOT NULL THEN 'retrying' WHEN lease_until>statement_timestamp() THEN 'running'
          ELSE 'pending' END)
     FROM ariadne.imports WHERE project_key=$1 AND (received_at>=$2 OR result IS NULL)",&[&key,&since]).await.map_err(|_|DB)?;
    for row in rows {
        let issue: &str = row.get(0);
        if !evidence.visible(issue) {
            continue;
        }
        let date = row.get::<_, DateTime<Utc>>(1).date_naive();
        let completed = row.get(2);
        let mut item = row.get(4);
        if date >= window.from {
            let catalog: Option<Value> = row.get(3);
            evidence.compare(issue, &mut item, catalog.as_ref(), completed);
        }
        window.record(date, completed, item);
    }
    Ok(window.finish())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()
    }

    #[test]
    fn missing_history_does_not_count_as_empty_text() {
        let mut w = Window::new(date(), 1).ok().unwrap();
        w.record(date(), None, json!({"state":"completed"}));
        for chars in [6, 10] {
            w.record(date(),None,json!({"state":"completed","input":{"summary_chars":chars,"empty_description":chars==6}}));
        }
        let v = w.finish();
        assert_eq!(
            v["input"]["current"],
            json!({"samples":2,"mean_summary_chars":8.0,"empty_description_rate":0.5})
        );
        assert_eq!(v["input"]["previous"]["samples"], 0);
        assert!(v["input"]["previous"]["empty_description_rate"].is_null());
    }

    #[test]
    fn cohorts_and_denominators() {
        let today = date();
        let mut w = Window::new(today, 2).ok().unwrap();
        let suggestion = json!({"state":"completed","decision":"suggest","reason":"model_match","model":"X","artifact":"aa","route":"vpn","actual":"vpn"});
        w.record(today - Days::new(4), None, suggestion.clone());
        w.record(today - Days::new(3), None, json!({"state":"pending"}));
        w.record(today - Days::new(2), None, suggestion.clone());
        w.record(today - Days::new(1), None, suggestion.clone());
        let mut mismatch = suggestion.clone();
        mismatch["artifact"] = json!("bb");
        mismatch["actual"] = json!("mail");
        mismatch["outcome"] = json!({"status":"applied","transition":"dispatch","commented":true});
        w.record(today, None, mismatch);
        let mut review = suggestion.clone();
        review["route"] = Value::Null;
        review["decision"] = json!("review");
        review["reason"] = json!("model_review");
        w.record(today, None, review);
        let mut rule = suggestion;
        rule["reason"] = json!("rule_match");
        rule["actual"] = Value::Null;
        rule["outcome"] = json!({"status":"review","reason":"conflict"});
        w.record(today, None, rule);
        w.record(today, None, json!({"state":"failed"}));
        let v = w.finish();
        let c = &v["summary"];
        assert_eq!(v["from"], "2025-12-31");
        assert_eq!(v["to"], "2026-01-01");
        assert_eq!(v["daily"][0]["accuracy"], 1.);
        assert_eq!(v["daily"][1]["accuracy"], 0.);
        assert_eq!(c["total"], 5);
        assert_eq!(c["completed"], 4);
        assert_eq!(c["accuracy"], 1. / 3.);
        assert_eq!(c["coverage"], 0.75);
        assert_eq!(c["automation_rate"], 0.25);
        assert_eq!(c["routing_errors"], 1);
        assert_eq!(c["dispatched"], 1);
        assert_eq!(c["commented"], 1);
        assert_eq!(v["queue"]["failed"], 1);
        assert_eq!(v["queue"]["pending"], 1);
        assert_eq!(v["versions"].as_array().unwrap().len(), 3);
        assert_eq!(v["versions"][0]["model"], Value::Null);
        let vpn = &v["routes"][1];
        assert_eq!(vpn["id"], "vpn");
        assert_eq!(vpn["previous"], 1);
        assert_eq!(vpn["predicted"], 3);
        assert_eq!(vpn["confirmed_predictions"], 2);
        for k in ["precision", "recall", "f1"] {
            assert_eq!(vpn[k], 0.5)
        }
        assert_eq!(
            v["matrix"][1],
            json!({"actual":"vpn","predicted":null,"count":1})
        );
    }

    #[test]
    fn confirmation_requires_independent_evidence() {
        let mut w = Window::new(date(), 1).ok().unwrap();
        let end = date().and_time(chrono::NaiveTime::MIN).and_utc();
        let mut auto = json!({"state":"completed","decision":"suggest","source_version":1,
    "actual":"vpn","route":"vpn","source":"resolved",
    "outcome":{"status":"applied","fields":["area"]},
    "history":[{"at":end,"source":"jira","version":3,"previous":"vpn","route":"vpn","status":"resolved"}]});
        w.record(date(), Some(end), auto.clone());
        assert_eq!(w.summary.confirmed, 0);
        auto["source"] = json!("feedback");
        auto["history"] = json!([{"at":end,"source":"feedback","status":"pending"},
 {"at":end,"source":"feedback","status":"rejected"},
 {"at":end,"source":"feedback","status":"accepted"},
 {"at":end,"source":"feedback","status":"accepted"}]);
        w.record(date(), Some(end), auto);
        let v = w.finish();
        assert_eq!(v["summary"]["corrections"], 1);
        assert_eq!(v["summary"]["confirmed"], 1);
        assert_eq!(
            v["feedback"],
            json!({"pending":1,"accepted":2,"rejected":1})
        );
    }
    #[test]
    fn empty_intervals_have_no_estimate() {
        for days in [0, 91] {
            assert!(Window::new(date(), days).is_err());
        }
        let v = Window::new(date(), 90).ok().unwrap().finish();
        assert_eq!(v["daily"].as_array().unwrap().len(), 90);
        for rate in ["accuracy", "automation_rate", "coverage"] {
            assert_eq!(v["summary"][rate], Value::Null);
        }
    }
}
