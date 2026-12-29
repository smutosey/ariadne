# Ariadne pilot API

The [OpenAPI document](openapi.json) describes the token API and local account administration. The [workspace](../backend/src/workspace.rs) uses the bundled Jira simulator for profiles without a connection ID. Use synthetic data on an isolated local host. The Compose base URL is `http://127.0.0.1:8787/api`.

## Optional OpenID Connect

GET `/api/oidc` reports whether [Keycloak](KEYCLOAK.md) is enabled. POST `/api/oidc/start` with `X-Ariadne: 1` from the workspace. The browser receives a short-lived HttpOnly flow cookie and an authorization URL. The callback at `/api/oidc/callback` consumes the single-use attempt and redirects to the workspace. The session endpoint exposes an optional `display` name alongside the stable `user` identifier. Use the same logout API as for local login. An OIDC session lasts at most 15 minutes. Ariadne API tokens remain separate.

## Operational analytics and feedback review

These project endpoints require a local session and X-Ariadne set to 1. See [OpenAPI](openapi.json) for the response fields and [the acceptance test](../deploy/check_analytics.py) for checked calculations.

- GET /projects/{key}/analytics?days=30 is available to every assigned role. The range is 1–90 UTC days inclusive. It returns daily intake, route and version metrics, the live matrix, text measurements, the queue, feedback, service health and the current time estimate. If the simulator cannot verify visibility, only unavailable and health are returned. The existing token endpoint /stats retains its original all-time semantics.
- PUT /projects/{key}/analytics/measurements takes revision and sample. Admins can set a study with a source, two nonempty sample counts, mean durations in seconds and explicit comparability confirmation. Use null to clear sample. The response returns the new revision. A stale revision returns 409.
- GET /projects/{key}/feedback/policy is available to operators and admins. PUT requires an admin and the current revision. Modes are all, selective and off. Both selective and off require confirm_auto set to true. At least one criterion is required for selective. Reasons and policy_revision on feedback entries describe the original review decision. See [policy tests](../deploy/check_review.py).

## Relevance labels and quality

GET /projects/{key}/relevance requires an admin or ML engineer cookie and X-Ariadne set to 1. It returns eligible issues in chronological order, a snapshot ID, a label revision, a stale flag and the current positive labels. Creation times are Unix milliseconds.

PUT /projects/{key}/relevance takes revision, snapshot and pairs. Each key in pairs is a validation issue ID. Each value is a nonempty array of unique earlier training IDs with the same route. Submit an empty map to clear the set. A changed snapshot or revision returns 409. Invalid links return 400. The new revision is returned on success. No training or routing action is triggered.

The project response includes models and, when comparing against a candidate, active_report. New reports include dataset_id, labels_revision and quality. Similarity models also include calibration counts and effective cutoffs. The [OpenAPI document](openapi.json) describes optional fields for legacy reports. The [API acceptance test](../deploy/check_quality.py) uses a fresh CPU installation.

## Operator desk

The [desk](../backend/src/desk.rs) and [manual dispatch](../backend/src/routing.rs) use a project operator or administrator session cookie and `X-Ariadne: 1`. Omit the Authorization header. These endpoints are limited to the simulator. The paths below are relative to `/api`.

1. GET `/projects/{key}/desk` returns the shared queue, field names, profile `revision`, `policy_revision` and the project-wide `blockers` list. The legacy `blocked` property contains the first reason or null. Each row has a status of `open`, `deferred`, `processing`, `locked` or `dispatched`. Immutable seed issues are locked and have version 0. The route is the confirmed destination for dispatched items and the prediction otherwise.
2. POST `/projects/{key}/check` with the issue key to preview a prediction. The response includes `ticket.author` as a string or null. Preview leaves the issue unchanged.
3. POST `/projects/{key}/desk/defer` with `issue`, `version` and `deferred` set to true to postpone an item for everyone or false to resume it. This updates Ariadne only. Resume before dispatch.
4. POST `/projects/{key}/desk/dispatch` with the selected profile route ID and the current revisions and version from the desk. This synthetic example assumes matching revisions.

```json
{"issue":"LAB-106","route":"remote","revision":1,"policy_revision":1,"version":1}
```

An administrator enables manual dispatch by setting `policy.manual` to true with all required fields and a complete dispatch mapping. Missing or omitted `manual` means false. This permission is independent of automatic routing's `enabled` switch and transition list. Global writes must be enabled and shadow mode off. Only an eligible completed import of an open, unassigned version 1 issue matching the profile type can be dispatched. Pending operations, prior writes and deferred items block dispatch.

Success returns `status: applied`, `manual: true`, `transition: dispatch`, version 2 and the confirmed field IDs. Manual dispatch does not post a comment. After a conflict (409) or an uncertain result, refresh the desk and inspect the simulator before taking another action. See the [request and response schemas](openapi.json).

## Simulator routing

These operations require the local admin session and `X-Ariadne: 1`. See [OpenAPI](openapi.json) and the [acceptance test](../deploy/check_routing.py).

- GET /projects/{key}/routing returns controls, valid fields and routes, and visible outcomes among the last 100 records.
- PUT /projects/{key}/routing takes `revision` and `policy`. A stale revision returns 409. Allowed modes are recommend, semi, auto and adaptive. Automatic dispatch requires an approved route and all mapped fields.
- POST /projects/{key}/routing/preview takes `issue` and a draft `policy`. The current global and shadow switches apply. A planned outcome describes intended actions. The simulator checks permissions again at write time.
- PUT /routing/global takes a boolean `enabled`. Each change invalidates prior write permissions for queued work. The response is an empty object.

The simulator admin endpoint rejects direct apply requests. Routing operations use an internal receipt. The audit records field names and action outcomes without comment bodies. The automation record can report a past publication while its comment text is hidden after access changes.

## Processing and recovery

All three endpoints require a local session and `X-Ariadne: 1`. The [schema](openapi.json) documents the payloads. The [acceptance test](../deploy/check_processing.py) exercises route confirmation, recovery and model changes.

- GET /projects/{key}/processing returns queue counts, first decisions, history, failure diagnostics and shadow metrics to an operator or admin. The pilot loads the visible project history in one response. Legacy results can lack model or completion metadata.
- PUT /projects/{key}/processing with `{"enabled":true}` changes tracking for future intake as admin. This does not activate a model or change the project's profile revision.
- PUT /projects/{key}/processing/priority takes `{"issue":"STD-106","attempt":3,"priority":2,"priority_revision":0}` as admin. Read both counters from GET /processing. Set Low (0), Normal (1, default) or High (2) for pending, retrying or failed items. Returns `{}` on success. Refresh after a 409 conflict. Invalid levels return 400. Failed items still require a retry.
- POST /projects/{key}/processing/retry with `{"issue":"STD-106","attempt":3}` requeues a failed job as admin. Use the current attempt from the report. An inaccessible issue returns 404. A stale attempt or an ineligible job returns 409.

## Synthetic Jira events

The simulator endpoints require an admin session and `X-Ariadne: 1`. GET /projects/{key}/simulator returns the mutable issues, delivery history, project metadata and webhook status. POST to the same path with an action of create, update, delete or replay. Set notify to false to simulate a missed delivery. Updates and deletes require the current version and key. Stale versions return 409. A failed delivery leaves the simulator edit committed. Retry with replay. Use synthetic data only.

POST /webhooks/jira requires the separate `X-Ariadne-Webhook` secret. Send either a flat simulator object with key and event (created, updated or deleted) or a Jira-shaped object such as `{"webhookEvent":"jira:issue_created","issue":{"key":"META-1"}}`. The latter also accepts jira:issue_updated and jira:issue_deleted. A successful response reports queued, duplicate or ignored. This is a simulator-specific contract. See the [schema](openapi.json) and [executable scenarios](../deploy/check_simulator.py).

## Route metadata

Profile reads and updates support [route_metadata](MODELS.md#route-descriptions). Submit the full profile and its current revision using the ordinary profile update endpoint. Each key must be an existing route ID. Each value needs at least one nonblank property. Multiline text is supported only in description. Duplicate terms within or across the two lists are rejected after trimming and lowercasing. Omit an entry to clear it. Profile save events list the changed section without the description text.

For a disposable synthetic deployment with local Qwen and a fresh LAB project, run `python3 deploy/check_route_catalog.py`. Use `node deploy/check_route_metadata.mjs` for STD in a browser. Supply ARIADNE_TEST_PORT above 10000 and ARIADNE_ADMIN_PASSWORD via the environment. Run sequentially because training and export share a slot.

## Project setup

These routes require the admin session cookie and `X-Ariadne: 1`. See [OpenAPI](openapi.json) and the [executable acceptance test](../deploy/check_setup.py).

- GET /setup/catalog lists simulator projects and valid combinations.
- POST /setup/preview takes project, issue_type, features, class_fields and optional training_jql. It returns counts, grouped combinations and sample keys. It saves nothing.
- POST /projects accepts a single profile under the profile key. Duplicate project keys return 409. Invalid mappings return 400. Use the existing revision-checked PUT route to update an installed project.

An empty training_jql selects resolved history from the chosen project and issue type. Combine `resolution IS NOT EMPTY`, `project = OPS`, `issuetype = Incident`, `labels = priority`, `labels != priority` and `created >= 2025-01-05` with AND, OR and parentheses. AND has higher precedence. Dates use UTC. Values are single tokens with optional double quotes. The limit is 1,024 UTF-8 bytes and 16 levels of parentheses. Each project condition must name the selected project, including inside an OR branch. Unknown clauses are rejected. The same grammar applies independently to search.jql. The local evaluator never sends free-form queries to Jira.

Profile aliases map additional output combinations to an existing route. Rules accept a required when group and optional any_of groups. Conditions within each group use AND, groups use OR. Optional minimum_confidence ranges from 0 to 1.

## Try a classification-only token

1. Sign in as admin. In STD, train a model and activate it.
2. Issue a token for project STD with just the `classify` scope. Capture its secret once and supply it through `ARIADNE_API_TOKEN`. Keep credentials out of source control, URLs, logs and shell history.
3. Run this Python 3 example locally. It prints only the returned decision and HTTP status codes.

```python
import json
import os
from urllib.error import HTTPError
from urllib.request import Request, urlopen

base = "http://127.0.0.1:8787/api/projects/"
headers = {
    "Authorization": "Bearer " + os.environ["ARIADNE_API_TOKEN"],
    "Content-Type": "application/json",
}
ticket = {"summary": "VPN disconnects", "description": "Tunnel drops after login"}
for path, body in [
    ("STD/classify", ticket),
    ("LAB/classify", ticket),
    ("STD/search", ticket),
    ("STD/train", {"revision": 0}),
]:
    request = Request(base + path, json.dumps(body).encode(), headers)
    try:
        with urlopen(request, timeout=60) as response:
            assert path == "STD/classify"
            print(response.status, json.load(response)["decision"])
    except HTTPError as error:
        assert path != "STD/classify" and error.code == 403
        print(error.code)
```

Expect one 200 and three 403 responses. Text requests use the project's issue type and supply an empty labels array. They create no Jira issue. A `review` response is a valid outcome. Search uses the inferred route, so the list can be empty. A classification response excludes similar tickets.

## Permissions

Each token grants its scopes across **all** its listed projects. Issue separate tokens when projects require different rights. Use `Authorization: Bearer <secret>`. No cookie or custom header is needed. A presented bearer credential takes precedence over cookies on project endpoints. An invalid bearer cannot fall back to a cookie.

The table gives paths relative to `/api/projects/{key}`. Cookie sessions require `X-Ariadne: 1` for these operations. The system administrator can perform every operation. Other users have one fixed role per assigned project.

| Scope | Operation | Additional local roles allowed |
|---|---|---|
| view | GET project | All assigned roles |
| configure | PUT project | project_admin |
| train | POST /train | ml_engineer |
| models | POST /activate, POST /rollback | ml_engineer |
| manage | GET /index, PUT /index | ml_engineer |
| check | POST /check with an existing issue key | operator |
| inbox | GET /inbox | operator |
| results | GET /results/{issue} | All assigned roles |
| classify | POST /classify | operator |
| search | POST /search | operator |
| stats | GET /stats | All assigned roles |

Profile and model mutations return the updated project. Pass the current `revision` from the project response. On 409, fetch the current revision and review changes before retrying. PUT accepts one profile as JSON or a single profile as YAML. Saving clears the model selection. Use the model name returned by training when activating a candidate.

Statistics count stored intake rows, completed decisions, reviews and suggestions. They do not measure prediction quality.

## Session-only project operations

These routes also use the project prefix and require the cookie and marker header. A token with the corresponding model or inbox scope cannot use them.

* An operator or admin can GET `/feedback` or POST a proposal with `issue`, `route` and the current project `revision`. Only admin can POST `{"accept":true}` or `{"accept":false}` to `/feedback/{id}`. See [feedback handling](../backend/src/feedback.rs).
* Admin can GET `/audit` with optional `category`, `q`, inclusive UTC dates `from` and `to`, and the previous page's `before` cursor. The [audit page](../backend/src/audit.rs) contains up to 100 entries.
* Admin can GET or PUT `/schedules/{kind}` for `train` and `index`. POST `{"cron":"0 3 * * *","timezone":"UTC"}` to `/schedules/{kind}/preview` for five upcoming occurrences. Add `enabled` and the schedule's own `revision` to save. POST `/schedules/{kind}/run` to enqueue a manual run. Check the [scheduler](../backend/src/schedule.rs) history for completion.

## Local administration

POST `/api/login` with `X-Ariadne: 1` and JSON fields `user` and `password`. Retain the HttpOnly SameSite=Strict cookie. Local password sessions last up to eight hours and end on restart. GET `/api/session` returns the project list and `roles` by project. Use `roles[key]` when rendering controls. The legacy `role` field represents only the first assigned project. POST `/api/logout` with the marker header to close the session.

All operations below require the admin cookie and `X-Ariadne: 1`. API tokens cannot administer accounts or issue other tokens.

* GET `/api/access` returns accounts, active token metadata and the scope list. Accounts with `managed: false` come from environment variables. The names admin, operator and viewer are reserved.
* POST `/api/access/users` replaces a managed account's entire role map. For example, update an existing user with `{"user":"analyst","enabled":true,"roles":{"STD":"operator","LAB":"viewer"}}`. On creation supply a password from a secret source, at least 16 characters and at most 1024 UTF-8 bytes. Omit it on subsequent updates to keep it. Each update invalidates previous sessions. Disable an account by setting `enabled` to false.
* POST `/api/access/tokens` with `{"name":"demo","projects":["STD"],"scopes":["classify"],"days":1}`. The response contains the only copy of the bearer secret returned by the service. Lifetime is 1–365 days.
* POST `/api/access/tokens/{id}/revoke` using the public ID from GET. Tokens are independent of local user sessions. Revoke them explicitly.

The [access implementation](../backend/src/access.rs) uses [Argon2id](https://docs.rs/argon2/0.5.3/argon2/) for managed passwords and stores digests of random token secrets. The [handlers](../backend/src/access_api.rs) accept JSON requests. The workspace body limit is 262144 bytes. Application errors return `{"error":"..."}`. Invalid JSON or content types may return plain text. Handle 401 for missing or expired credentials, 403 for denied access, 404 for absent results, 429 for throttling or concurrent training and 503 for database outages.

## Local model selection

### Hybrid classification

Read the project revision and `hybrid_name` from `GET /api/projects/{key}`. To evaluate Word TF-IDF with a local Qwen fallback, send the following body to `POST /api/projects/{key}/train`, replacing the revision with the current value.

```json
{"revision":3,"include_qwen":true,"hybrid_threshold":0.8}
```

The optional cutoff is greater than 0 and at most 1. It requires base Qwen and excludes LoRA. Omission retains the existing training path. The hybrid replaces standalone Qwen in this comparison. The report includes `hybrid_threshold` and `qwen_calls` on its row. Use the returned revision and `hybrid_name` as `model` for manual activation. On a hybrid prediction, inspect `classifier_stage` when present. A stage of `qwen_unavailable` means a reviewer must decide. With `qwen_input_too_long`, the combined input exceeded the 4096-byte Qwen budget. No truncated text is sent. A Qwen suggestion has no numeric confidence. Never substitute the Word score for it.

### Standalone Qwen

GET /api/projects/{key} returns `qwen` (disabled, offline or ready) and `qwen_name`. POST to the project's /train route with `{"revision":1,"include_qwen":true}` using the current revision. Set the flag to false to train TF-IDF alone. Omitting it uses the installation setting. Activate a returned model name using /activate with the new revision. Unavailable Qwen cannot be activated or restored using rollback. Service unavailability returns 503.

The project also returns `lora` and `lora_name`. Send `{"revision":1,"include_qwen":true,"include_lora":true}` with the current revision to evaluate an installed project adapter. The API defaults to `include_lora: false`. Use the returned model name to activate it. The comparison records `adapter_sha256`. Missing or changed adapters prevent serving that active model. The API never updates Qwen weights. See the [training guide](../ml/LORA.md).

## Model activation policy

GET /api/projects/{key} returns activation and evaluation. Both start as null. PUT /api/projects/{key}/activation requires an installation admin session, X-Ariadne set to 1 and the current project revision. The response is the updated project. Example for the synthetic STD exercise after the first manual activation

~~~json
{"revision":3,"activation":{"model":"Char TF-IDF","min_samples":4,"min_accuracy":1,"min_macro_f1":1}}
~~~

Use `{"revision":4,"activation":null}` to disable. Replace the revision in either example with the current value. An invalid policy or missing baseline is rejected with 400, an unauthorized role with 403 and a stale revision with 409. Schema errors can return 422. Saving settings increments the revision, clears the last evaluation and preserves existing selections.

Evaluation result codes are passed, samples, accuracy, macro_f1, invalid and manual. Only passed changes the active artifact. The first failing condition is reported. The policy does not grant activation rights to train-only tokens. The audit actions activation_policy, trained and auto_activate record settings, pending candidates and automatic promotions respectively. See [operator instructions](GUIDE.md#model-activation).

## Experiments

Use project paths under /api/projects/{key}. Cookie mutations require X-Ariadne set to 1. See the [schema](openapi.json) and [methodology](EXPERIMENTS.md).

- GET /experiments with view scope lists up to 50 runs, newest first. Historical aggregates are stored separately from inference artifacts.
- POST /train with train scope accepts an optional tuning object. Explicit tuning always leaves the resulting bundle pending. Without tuning, standard training and its activation policy are unchanged. Example

~~~json
{"revision":3,"include_qwen":false,"include_lora":false,"tuning":{"min_df":1,"quantile":0.5,"hybrid":true}}
~~~

- POST /experiments with train scope takes the current revision and pending TF-IDF model name, for example `{"revision":4,"model":"Hybrid TF-IDF"}`. It returns an aggregate test report and records the comparison. A missing baseline, legacy bundle or empty cohort returns 400.
- POST /experiments/pool requires an installation administrator session. Provide revision, source, source_revision, mapping from source route IDs to target route IDs, model and tuning. This run is temporary. Missing mappings, feature mismatch and absence of distinct examples produce 400.
- POST /experiments/sft requires an installation administrator session and current revision. Returns a private JSON file with synthetic examples from STD or LAB. Do not log the response. The audit event contains the revision only.

Stale revisions return 409. Concurrent training and evaluation share a capacity limit and can return 429.

## Training coverage by route

Set optional `activation.min_train_per_route` to a positive integer to require that many training rows in every configured route before automatic promotion. Omit it to disable this check. On insufficient support, `evaluation.result` is `training_support` and `smallest_train` gives the observed minimum. Missing or inconsistent route counts fail validation. In class reports, `training` counts the full train split before prompt selection and `support` counts ground truth in the scored split. Older reports may lack training counts.

For manual comparisons send `qwen_per_route` (1–8) with `include_qwen: true` and `include_lora: false`. This disables automatic promotion for the run. Omit the limit for installation defaults. Reports can include the limit and `prompt_sha256` for comparing prompt configurations.

## Class discovery

Optional profile field `new_classes` has three required members when present. Example for DESK with components as the class field.

```json
{"new_classes":{"mode":"threshold","minimum":5,"excluded":[{"components":["support"]}]}}
```

Omitting the policy selects manual approval. Modes are `manual`, `next` and `threshold`. The latter requires at least `minimum` matching resolved issues per combination (1 through 1,000,000). The other modes ignore the valid stored minimum. Exclusions must be valid catalog combinations disjoint from each other, routes and aliases. The existing setup preview returns all matching groups. Filter out these three sets to find pending groups. After successful standard admin or scheduler training, the validation experiment may include `added_routes` with the generated route IDs. [Operator instructions](GUIDE.md#class-discovery).

## Qwen retrieval

For a project training run use the current revision, for example

```json
{"revision":7,"include_qwen":true,"include_lora":false,"qwen_neighbors":5}
```

Omit `qwen_per_route` when using `qwen_neighbors` (integer from 1 to 8). The candidate requires manual activation and skips class discovery. Reports and experiment scores can include `mean_prompt_tokens`, `max_prompt_tokens`, `mean_ms` and `p95_ms`. Token counts come from the server usage field and can be absent on older reports. For retrieval, `prompt_sha256` identifies the static instructions, retrieval configuration and frozen index. Each ticket receives its own examples. [Method](../ml/qwen-scale.md).

## Historical training labels

Local admin cookie and X-Ariadne header required. `GET /api/projects/{key}/labels` returns the snapshot, decision version, effective dataset ID, counts, page and optional Char TF-IDF comparison. Filters are `flagged` (default), `reviewed`, `quarantine` and `all`. Use `q` for issue key prefix and `offset` for zero-based pagination in pages of 40. When `semantic_available` is true use `semantic=true` to include local E5 findings. The endpoint returns issue text. Avoid logging responses.

Send a decision with `POST /api/projects/{key}/labels`. Replace the snapshot and select a training issue and a route from the current project.

```json
{"snapshot":"replace-with-current-snapshot","issue":"DESK-1","action":"correct","route":"billing"}
```

Other actions are `approve`, `quarantine` and `reset`. Omit route for these. A stale snapshot returns 409. Refresh before making another decision. Validation edits are rejected. Saving increments the project revision and review version, invalidates the candidate and leaves the active model in place. The original label includes any applicable accepted feedback. Only the latest matching decision applies. `review_version` identifies historical review decisions. `labels_revision` continues to refer to relevance judgments. See the [schema](openapi.json).

## Scan policy and batch decisions

The admin-only labels endpoint also accepts `PUT /api/projects/{key}/labels` with the current snapshot and all policy fields.

```json
{"snapshot":"replace-with-current-snapshot","lexical":0.8,"semantic":0.94,"auto_scan":false}
```

Both thresholds are inclusive in [0.5, 1]. The boolean auto_scan adds E5 to the pre-training report. A GET query with semantic=true requests a one-off E5 scan separately. A settings update increments the project revision and preserves the candidate. A stale snapshot returns HTTP 409.

For batch review use POST with exactly one of issue or issues. The latter must contain 1–100 distinct training keys in the project.

```json
{"snapshot":"replace-with-current-snapshot","issues":["DESK-1","DESK-2"],"action":"quarantine"}
```

The batch uses one transaction and one project revision. Each selected row gets a separate sequential review version and audit event. Any invalid action, route or row rejects the entire request. Training model reports and validation experiments include data_quality on new runs. Counts refer to unresolved original findings before applying corrections. No issue bodies or key lists are stored in the aggregate report.

## Local pair analysis

A local admin session and X-Ariadne header are required. GET /api/projects/{key}/labels includes qwen_available. POST /api/projects/{key}/labels/analyze accepts the current snapshot, the scan mode and 1–40 unique IDs with a peer in that scan.

```json
{"snapshot":"replace-with-current-snapshot","semantic":false,"issues":["DESK-123"]}
```

The server derives peers and compares plain request texts locally. A stale snapshot returns 409. Refresh before retrying. Results follow request order and include issue, peer, action, object, verdict and reason. A pair whose escaped JSON exceeds 3,200 bytes returns unclear with context_limit. Inconsistent ratings across input orders return unclear with order_disagreement. No decisions are stored. See [OpenAPI](openapi.json).

## Search index modes

GET /api/projects/{key}/index returns mode, events_available, polling and the current snapshot. PUT accepts one mode, for example

```json
{"mode":"events"}
```

Choose training, schedule, events or hybrid. The legacy polling field maps true to hybrid and false to schedule. Do not send both fields. The webhook response for updated and deleted retains status ignored for classification and reports index_changed for retrieval. The event body contains no trusted state beyond the issue key. See [index modes](GUIDE.md#index-update-modes).

## Operational boundaries

Schedule endpoints require the system admin session, including preview and manual execution. The manage token scope controls the index mode only. Neither schedule nor system is an issuable token scope. Project access and endpoint scope are both required. Revocation invalidates the next token request. Restoring a backup expires previously issued API tokens.

The simulator webhook may include an optional fields payload. Ariadne discards it while decoding, validates the envelope, and reads current issue data by key. Only the flat format rejects all unknown top-level properties. The Jira envelope ignores extra context but rejects top-level event, key or fields. Mixed envelopes and malformed JSON return 400. See the [local contract](JIRA-CONTRACT.md).

New profile save events include details.changed_sections with top-level section names. An empty array records a save without differences. Older events may omit the field. Actor and revision are recorded separately. The audit export omits the before and after values of the changed sections.

## Jira connections

[Connections](CONNECTIONS.md) require the local admin cookie and X-Ariadne set to 1. GET /connections returns public targets and saved settings. POST /connections creates a record with rev 0 or updates it by id and rev. Use the saved rev for POST /connections/{id}/check, /edit and /remove. A stale revision yields 409. Check returns a report with ok and either permissions or an error. For edit, omit confirm for preview. An exact issue key in confirm requests a write when enabled. Use the [OpenAPI schemas](openapi.json) for request fields.

For [encrypted Jira accounts](CONNECTIONS.md), use credential = @encrypted in config. Supply a write-only credentials object with username and secret for Basic, secret for Bearer, and optional ca for PEM roots. Omit credentials on an update to retain them at the same destination. Use clear = true to confirm switching away from encrypted storage. The list returns vault availability and authorized manual write URLs. Neither plaintext nor ciphertext is returned.

## Project sources and YAML

POST /setup/catalog with connection and connection_revision to list projects. Include project to load field details. Send those same reference fields to /setup/preview. For POST /projects place connection inside profile and connection_revision beside profile. Legacy profiles omit both. A configured source cannot be replaced in a profile update.

POST /connections/yaml accepts exactly one of config and yaml. POST /setup/yaml accepts profile or yaml. POST /projects/{key}/settings/{kind}/yaml accepts settings or yaml for routing, train or index. Each conversion returns the parsed object and the YAML representation without saving or running the configuration. See the [transfer guide](CONNECTIONS.md#transfer-configuration).
