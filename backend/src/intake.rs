//! Local simulator events and recovery polling share one durable PostgreSQL queue.
use super::*;
use axum::Extension;
use subtle::ConstantTimeEq;
use tokio::sync::Notify;

#[derive(Clone)]
struct Intake {
    secret: Option<Arc<str>>,
    poll: bool,
    wake: Arc<Notify>,
}

impl Intake {
    fn new(mode: &str, secret: Option<String>) -> Result<Self, String> {
        let secret = secret.filter(|s| !s.trim().is_empty());
        let (poll, secret) = match mode {
            "poll" => (true, None),
            "hybrid" => (true, secret),
            "webhook" if secret.is_some() => (false, secret),
            "webhook" => return Err("Webhook mode requires ARIADNE_WEBHOOK_SECRET".into()),
            _ => return Err("Expected ARIADNE_INTAKE_MODE hybrid, webhook or poll".into()),
        };
        Ok(Self {
            secret: secret.map(Arc::from),
            poll,
            wake: Arc::new(Notify::new()),
        })
    }

    fn authenticate(&self, headers: &HeaderMap) -> bool {
        let mut values = headers.get_all("x-ariadne-webhook").iter();
        matches!((&self.secret,values.next(),values.next()), (Some(expected),Some(value),None)
            if bool::from(expected.as_bytes().ct_eq(value.as_bytes())))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Created,
    Updated,
    Deleted,
}

struct Event {
    event: Kind,
    key: String,
}

// The issue contents are fetched by key. Skip untrusted fields while decoding,
// even when they precede the event discriminator in a large Jira envelope.
impl<'de> Deserialize<'de> for Event {
    fn deserialize<D: serde::Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        use serde::de::{Error as _, IgnoredAny, MapAccess, Visitor};

        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "camelCase")]
        enum Field {
            Event,
            Key,
            Fields,
            WebhookEvent,
            Issue,
            #[serde(other)]
            Other,
        }
        // Deserialize a JSON object explicitly: serde's default struct decoder
        // also accepts positional arrays, which are not valid issue envelopes.
        struct JiraIssue(String);
        impl<'de> Deserialize<'de> for JiraIssue {
            fn deserialize<D: serde::Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
                struct Issue;
                impl<'de> Visitor<'de> for Issue {
                    type Value = JiraIssue;
                    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                        f.write_str("an issue object")
                    }
                    fn visit_map<M: MapAccess<'de>>(
                        self,
                        mut map: M,
                    ) -> Result<JiraIssue, M::Error> {
                        let mut key = None;
                        while let Some(field) = map.next_key::<Field>()? {
                            if matches!(field, Field::Key) {
                                if key.is_some() {
                                    return Err(M::Error::duplicate_field("key"));
                                }
                                key = Some(map.next_value()?);
                            } else {
                                map.next_value::<IgnoredAny>()?;
                            }
                        }
                        key.map(JiraIssue)
                            .ok_or_else(|| M::Error::missing_field("key"))
                    }
                }
                input.deserialize_map(Issue)
            }
        }

        struct Envelope;
        impl<'de> Visitor<'de> for Envelope {
            type Value = Event;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a Jira issue event or simulator event")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Event, M::Error> {
                let mut event = None;
                let mut key = None;
                let mut fields = false;
                let mut webhook = None;
                let mut issue = None;
                let mut extra = false;
                while let Some(field) = map.next_key::<Field>()? {
                    match field {
                        Field::Event if event.is_none() => event = Some(map.next_value()?),
                        Field::Key if key.is_none() => key = Some(map.next_value()?),
                        Field::Fields if !fields => {
                            fields = true;
                            map.next_value::<IgnoredAny>()?;
                        }
                        Field::WebhookEvent if webhook.is_none() => {
                            webhook = Some(map.next_value::<String>()?)
                        }
                        Field::Issue if issue.is_none() => {
                            issue = Some(map.next_value::<JiraIssue>()?.0)
                        }
                        Field::Other => {
                            extra = true;
                            map.next_value::<IgnoredAny>()?;
                        }
                        _ => return Err(M::Error::custom("Duplicate webhook property")),
                    }
                }
                match (event, key, webhook.as_deref(), issue) {
                    (Some(event), Some(key), None, None) if !extra => Ok(Event { event, key }),
                    (None, None, Some(name), Some(key)) if !fields => {
                        let event = match name {
                            "jira:issue_created" => Kind::Created,
                            "jira:issue_updated" => Kind::Updated,
                            "jira:issue_deleted" => Kind::Deleted,
                            _ => return Err(M::Error::custom("Unsupported Jira event")),
                        };
                        Ok(Event { event, key })
                    }
                    _ => Err(M::Error::custom("Invalid webhook envelope")),
                }
            }
        }
        input.deserialize_map(Envelope)
    }
}

async fn deliver(
    db: &Store,
    intake: &Intake,
    headers: &HeaderMap,
    event: Event,
) -> Result<&'static str, String> {
    if !intake.authenticate(headers) {
        return Err("denied".into());
    }
    let project = event
        .key
        .split_once('-')
        .map(|(p, _)| p)
        .ok_or("Invalid issue key")?;
    if event.key.len() > 128 || !crate::jira::scoped(project, &event.key) {
        return Err("Invalid issue key".into());
    }
    if !matches!(event.event, Kind::Created) {
        db.get(project).await?;
        return Ok("ignored");
    }
    // Acknowledge only after the insert commits. The foreign key rejects unknown projects.
    if db.enqueue(project, &event.key).await? {
        intake.wake.notify_one();
        Ok("queued")
    } else {
        Ok("duplicate")
    }
}

async fn webhook(
    State(app): State<Shared>,
    Extension(intake): Extension<Intake>,
    headers: HeaderMap,
    body: Result<Json<Event>, axum::extract::rejection::JsonRejection>,
) -> Api {
    let Json(event) = body.map_err(|_| "Invalid webhook envelope")?;
    let issue = event.key.clone();
    let status = deliver(&app.db, &intake, &headers, event).await?;
    if status == "ignored" {
        let project = issue.split_once('-').ok_or("Invalid issue key")?.0;
        let changed = search_index::event(&app, project, &issue).await?;
        return Ok(Json(json!({"status":status,"index_changed":changed})));
    }
    Ok(Json(json!({"status":status})))
}

async fn discover(app: &App, project: &str, wake: &Notify) -> Result<(), String> {
    let p = app.db.get(project).await?.profile;
    let rows = app
        .source(&p)
        .await?
        .discover(
            project,
            p["issue_type"].as_str().ok_or("Missing type")?,
            &project::fields(&p),
        )
        .await?;
    for row in rows {
        if app.db.enqueue(project, &row.key).await? {
            wake.notify_one();
        }
    }
    Ok(())
}

fn config() -> Result<Intake, String> {
    let mode = std::env::var("ARIADNE_INTAKE_MODE").unwrap_or_else(|_| "hybrid".into());
    Intake::new(&mode, std::env::var("ARIADNE_WEBHOOK_SECRET").ok())
}

pub(super) fn webhook_enabled() -> bool {
    config().is_ok_and(|settings| settings.secret.is_some())
}

fn worker_count(value: Option<&str>) -> Result<usize, String> {
    value
        .unwrap_or("2")
        .parse()
        .ok()
        .filter(|n| (1..=8).contains(n))
        .ok_or_else(|| "Expected ARIADNE_IMPORT_WORKERS from 1 to 8".to_owned())
}

async fn worker(app: Shared, wake: Arc<Notify>, mut cursor: usize) {
    loop {
        let mut active = false;
        if let Ok(keys) = app.auth.keys().await {
            // Advance after one claim, even when a project has a large backlog.
            for _ in 0..keys.len() {
                let key = &keys[cursor % keys.len()];
                cursor = (cursor + 1) % keys.len();
                match process_import(&app, key).await {
                    Ok(true) => {
                        active = true;
                        break;
                    }
                    Ok(false) => {}
                    Err(_) => eprintln!("Import worker unavailable. Retrying in the next cycle."),
                }
            }
        }
        if !active {
            // A periodic sweep also recovers expired leases without any new events.
            let _ = tokio::time::timeout(Duration::from_secs(1), wake.notified()).await;
        }
    }
}

pub(super) fn start(app: Shared) -> Result<Router<Shared>, String> {
    let intake = config()?;
    let workers = worker_count(std::env::var("ARIADNE_IMPORT_WORKERS").ok().as_deref())?;
    if intake.poll {
        let poller = app.clone();
        let wake = intake.wake.clone();
        tokio::spawn(async move {
            loop {
                if let Ok(keys) = poller.auth.keys().await {
                    for key in keys {
                        if discover(&poller, &key, &wake).await.is_err() {
                            eprintln!("Intake unavailable. Retrying in the next cycle.");
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        });
    }
    for i in 0..workers {
        tokio::spawn(worker(app.clone(), intake.wake.clone(), i));
    }
    Ok(Router::new()
        .route("/api/webhooks/jira", post(webhook))
        .layer(Extension(intake)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_intake_concurrency() {
        assert_eq!(worker_count(None).unwrap(), 2);
        for n in 1..=8 {
            assert_eq!(worker_count(Some(&n.to_string())).unwrap(), n);
        }
        for n in ["", "0", "9", "-1", "unbounded"] {
            assert!(worker_count(Some(n)).is_err());
        }
    }
    fn auth() -> (String, HeaderMap) {
        let token = random_id();
        let mut headers = HeaderMap::new();
        headers.insert("x-ariadne-webhook", token.parse().unwrap());
        (token, headers)
    }

    #[test]
    fn channels_fail_closed() {
        let (token, mut headers) = auth();
        let hybrid = Intake::new("hybrid", Some(token.clone())).unwrap();
        assert!(hybrid.poll && hybrid.authenticate(&headers));
        let webhook = Intake::new("webhook", Some(token.clone())).unwrap();
        assert!(!webhook.poll && webhook.authenticate(&headers));
        let poll = Intake::new("poll", Some(token)).unwrap();
        assert!(poll.poll && !poll.authenticate(&headers));
        assert!(!Intake::new("hybrid", None).unwrap().authenticate(&headers));
        assert!(Intake::new("webhook", Some(String::new())).is_err());
        assert!(Intake::new("other", None).is_err());
        headers.append("x-ariadne-webhook", random_id().parse().unwrap());
        assert!(!hybrid.authenticate(&headers));
        assert!(!hybrid.authenticate(&HeaderMap::new()));
    }

    #[tokio::test]
    #[ignore = "requires isolated ARIADNE_TEST_DATABASE_URL"]
    async fn concurrent_webhook_and_poll_share_one_result() {
        let url = std::env::var("ARIADNE_TEST_DATABASE_URL").unwrap();
        let a = workstore::connect(&url).await.unwrap();
        let b = workstore::connect(&url).await.unwrap();
        let key = format!("EX{:032X}", rand::random::<u128>());
        a.seed(&key, &json!({})).await.unwrap();
        let (token, headers) = auth();
        let intake = Intake::new("hybrid", Some(token)).unwrap();
        let issue = format!("{key}-1");
        let event = |event| Event {
            event,
            key: issue.clone(),
        };
        assert_eq!(
            deliver(&a, &intake, &HeaderMap::new(), event(Kind::Created))
                .await
                .unwrap_err(),
            "denied"
        );
        for kind in [Kind::Updated, Kind::Deleted] {
            assert_eq!(
                deliver(&a, &intake, &headers, event(kind)).await.unwrap(),
                "ignored"
            );
        }
        assert!(b.claim(&key).await.unwrap().is_none());
        let (push, pull) = tokio::join!(
            deliver(&a, &intake, &headers, event(Kind::Created)),
            b.enqueue(&key, &issue)
        );
        assert_ne!(push.unwrap() == "queued", pull.unwrap());
        let job = b.claim(&key).await.unwrap().unwrap();
        let result = json!({"decision":"review"});
        a.finish(&key, &job, &result).await.unwrap();
        assert_eq!(
            deliver(&a, &intake, &headers, event(Kind::Created))
                .await
                .unwrap(),
            "duplicate"
        );
        assert!(!b.enqueue(&key, &issue).await.unwrap());
        assert!(a.claim(&key).await.unwrap().is_none());
        assert_eq!(b.get_result(&key, &issue).await.unwrap(), Some(result));
        for i in [2, 3] {
            let issue = format!("{key}-{i}");
            let push = deliver(
                &a,
                &intake,
                &headers,
                Event {
                    event: Kind::Created,
                    key: issue.clone(),
                },
            );
            if i == 2 {
                assert!(b.enqueue(&key, &issue).await.unwrap());
                assert_eq!(push.await.unwrap(), "duplicate");
            } else {
                assert_eq!(push.await.unwrap(), "queued");
                assert!(!b.enqueue(&key, &issue).await.unwrap());
            }
            let job = b.claim(&key).await.unwrap().unwrap();
            assert_eq!(job.issue_id, issue);
            assert_eq!(job.attempt, 1);
            a.finish(&key, &job, &json!({"decision":"review"}))
                .await
                .unwrap();
            assert!(a.claim(&key).await.unwrap().is_none());
        }
        for table in ["imports", "audit", "projects"] {
            a.client
                .execute(
                    &format!("DELETE FROM ariadne.{table} WHERE project_key=$1"),
                    &[&key],
                )
                .await
                .unwrap();
        }
    }
}

#[test]
fn accepts_discarded_fields_but_rejects_unknown_envelopes() {
    let parse = |value| serde_json::from_value::<Event>(value);
    let valid = json!({"key":"STD-1","event":"updated","fields":{"extra":["ignored"]}});
    assert!(parse(valid.clone()).is_ok());
    let mut invalid = valid;
    invalid["route"] = json!("foreign");
    assert!(parse(invalid).is_err());
    assert!(parse(json!({"fields":{"key":"STD-1"},"event":"created"})).is_err());
}

#[test]
fn jira_event_normalization() {
    for name in ["created", "updated", "deleted"] {
        let event: Event = serde_json::from_value(json!({
            "issue": {"key":"STD-17", "fields":{"summary":"ignored"}},
            "timestamp": 1, "user": {}, "changelog": {"items":[]},
            "webhookEvent": format!("jira:issue_{name}")
        }))
        .unwrap();
        assert_eq!(event.key, "STD-17");
        assert!(matches!(
            (name, event.event),
            ("created", Kind::Created) | ("updated", Kind::Updated) | ("deleted", Kind::Deleted)
        ));
    }
}

#[test]
fn ambiguous_envelopes_are_rejected() {
    let base = json!({"webhookEvent":"jira:issue_created","issue":{"key":"STD-17"}});
    for field in ["event", "key", "fields"] {
        let mut mixed = base.clone();
        mixed[field] = Value::Null;
        assert!(serde_json::from_value::<Event>(mixed).is_err());
    }
    for raw in [
        r#"{"issue":{"key":"STD-1","key":"STD-2"},"webhookEvent":"jira:issue_created"}"#,
        r#"{"issue":{"key":"STD-1"},"webhookEvent":"jira:issue_created","webhookEvent":"jira:issue_deleted"}"#,
        r#"{"issue":["STD-17"],"webhookEvent":"jira:issue_created"}"#,
        r#"{"issue":{},"webhookEvent":"jira:issue_created"}"#,
        r#"{"issue":{"key":"STD-1"},"webhookEvent":"jira:issue_moved"}"#,
        r#"{"key":"STD-1","event":"created","issue":{"key":"STD-1"}}"#,
    ] {
        assert!(serde_json::from_str::<Event>(raw).is_err());
    }
}
