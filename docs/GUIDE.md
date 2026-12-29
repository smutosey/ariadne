# Ariadne workspace guide

This walkthrough uses only the bundled synthetic Jira simulator. No Jira account, API key, cloud model or GPU is required. Project automation can edit only simulated issues. Separate [manual connection controls](CONNECTIONS.md#write-controls) require an explicit write grant.

## Launch on Linux

Install Docker Engine and the Compose plugin. From the repository root in Bash, build and start the CPU demo.

    bash deploy/compose.sh --build --demo

The [launcher](../deploy/compose.sh) in the default hybrid mode reads three distinct secrets from the environment or prompts without echoing them. Save them in a password manager before starting. The launcher does not save a copy.

- `ARIADNE_ADMIN_PASSWORD` needs at least 16 characters. Sign in as **admin** at [the workspace](http://127.0.0.1:8787/workspace). Changing this password recreates the workspace and invalidates browser sessions.
- `ARIADNE_DB_PASSWORD` and `ARIADNE_WEBHOOK_SECRET` each require at least 32 hexadecimal characters. Generate separate values and reuse them across launches. The existing database volume expects the original password.

The [lab](http://127.0.0.1:8788/) runs independent experiments. For later launches, use `bash deploy/compose.sh --demo`. Add `--isolated` to run the application on internal Docker networks behind fixed local relays. Keep the same mode flags across launches. Stop the previous stack before switching modes.

    bash deploy/compose.sh --stop

Stopping retains the database, model and simulator volumes. See the [Compose CLI guide](../deploy/README.md) for deployment details.

## Add a project

1. Sign in as **admin** and open **New project**. Keep **Built-in Jira simulator** for this walkthrough. See [connection selection and YAML](CONNECTIONS.md#bind-a-project) for other sites. STD and LAB are already installed. DESK offers a standard components list. OPS offers three dependent fields. This creates an Ariadne configuration for an existing simulator project. The Jira site and its issues remain unchanged.
2. Select OPS, keep the three output fields and choose **Priority only**. **Preview history** shows 16 of 32 resolved issues and four distinct combinations. Select fewer fields to group by just those values. The sample contains at most five issue keys.
3. Edit route IDs, exclude a class or merge its examples into a target route. **Add class** lets you add the legal refunds combination without examples. Leave at least two represented classes in the first 80% of the selected history and at least five eligible records overall for training.
4. Choose **Create project**. In **Profile**, edit the filter, inspect merges and preview history again to add unconfigured combinations. Save the draft to include changes in future training. The preview counts candidates before exclusions and merging.
5. In **Models**, train and activate a candidate. Try OPS-101. Give other users project roles in **Access**. Setup and history preview require an installation administrator.

Training filters use a [local JQL subset](API.md#project-setup). They do not narrow the similar-issue index. Excluded combinations are omitted from both training and search until mapped.

## Simulate a Jira issue

1. Sign in as **admin**, select STD and open **Jira simulator**. Built-in samples are read-only. Choose **New issue**, enter a synthetic summary and add the label `vpn`. Keep **Service access**, both readers and **Send webhook** enabled. Click **Create issue**.
2. Open **Check issue** to inspect the current route. In STD the default rule suggests network. The original decision appears in **Incoming issues** after the asynchronous worker processes the event. Delivery confirmation alone does not mean classification has finished.
3. Return to the simulator, select the issue, replace the label with `payment` and save. **Replay creation** sends another creation event for the same key. The stored initial decision stays intact. A manual check now suggests billing.
4. To test recovery, create another open issue with **Send webhook** off in hybrid mode. The poller waits 30 seconds between scans. Keep it open until it appears. Webhook-only mode will need a replay.
5. For search testing, activate a model, select a routing combination, mark a simulated issue **Resolved**, then refresh the index. Only history visible to all readers of the current issue may appear. Removing **Service access** hides a ticket from normal Jira requests. The simulator administrator can still edit it. Selecting no readers suppresses recommendations.
6. Reopen by clearing **Resolved** or delete a disposable issue. These actions change the simulator. The original intake record and audit data remain in PostgreSQL. Read the [operational limits](decisions/045-simulator-intake.md) before restoring volumes.

## Routing in the simulator

1. Sign in as admin and select LAB. Leave shadow mode off in **Processing**. Create a synthetic issue in **Jira simulator** with the label `vpn` and no routing fields. Copy its key.
2. Open **Routing**. Select **Enable project routing** in the draft and **Fill fields**. Choose `customfield_101`. Enter the issue key and click **Preview actions**. With the global switch off the preview reports `writes_disabled`.
3. Check other projects before choosing **Enable global writes**. It affects all enabled policies. Preview again to see the planned field. Saving a policy affects newly queued issues only. Create another issue with the same label, then refresh **Routing**. Verify the actual field under **Jira simulator → Applied actions**.
4. For **Fill and dispatch**, select both fields and allow only `remote`. A new `vpn` issue moves to Dispatched and stays open. A `payment` issue gets its fields without a transition. **Recommend only** makes no changes. **Adaptive** requires a numeric score from a model that agrees with the chosen route. The initial limits of 0.80 and 0.95 are demonstration settings. Qwen supplies no numeric confidence.
5. For comments, train and activate a model, refresh the search index and select **Publish recommendations**. The simulator checks that every reader can see each reference. An empty audience or empty list produces no comment. A later loss of visibility hides the comment.
6. Click **Stop all writes** when finished. This preserves existing edits. Shadow mode also blocks the project. Changing the project profile clears its routing policy. Imported YAML cannot enable writes.

Only new, open, unassigned simulator issues at version 1 qualify. Manual checks, previews and repeated webhooks never reapply actions. Review conflicts and uncertain results in **Routing** and inspect the simulator before editing manually.

## Shadow mode and recovery

In Processing, admins can set Queue priority on pending, retrying and failed issues. Choose Low, Normal (default) or High. Each level gives an issue a five-minute head start among eligible jobs in its project. Older jobs can still go first. Workers rotate between projects. A change does not interrupt work, skip retry delays or restart failed jobs. Use Retry separately. Refresh the report if another admin or worker changed the issue.

For a cold backup and an isolated restore, follow the [operator guide](../deploy/BACKUP.md).

1. Select STD and open **Processing** as admin. Turn on **Track new issues**. Only newly enqueued issues join the comparison. Disabling tracking preserves previous results. Operators can inspect their assigned projects. Only admins can change tracking and requeue a failed job.
2. In **Jira simulator**, create an open synthetic issue with the label `vpn`. Wait for its initial decision. With the default STD rules it suggests network. Use **Refresh** or wait for the ten-second refresh while Processing is visible.
3. Edit the same issue, set routing fields to accounts and mark it resolved. Save. The decision remains network while the confirmed route becomes billing. Expand the row to inspect versions, model, route changes and attempts. Reopening cancels confirmation from resolution. The latest accepted feedback after the first decision takes precedence.
4. Agreement is the number of matching suggestions divided by confirmed cases with a suggestion. The report counts confirmed human reviews separately. Missing confirmation, previously resolved inputs and unmapped outputs cannot establish agreement. Metrics include rule decisions. Only readable issues contribute.
5. For a recovery exercise, create an issue with **Send webhook** on and **Service access** off. After three failures the task stops. Restore access in the simulator, then expand the failed row and select **Retry job**. The attempt counter continues across manual retries. The retry acts on the current issue with the current project configuration.

The processing queue is separate from the schedule history. Recovery never sends a Jira write. See [the decision record](decisions/046-shadow-processing.md) for retention and comparison limits.

## First shift

1. Choose EN or RU in the header. The browser remembers the choice. This changes interface text. Route names belong to your project.
2. Select STD and check STD-101. Expect network and a standard components field. Select LAB and check LAB-101. Expect remote and two custom fields. This demonstrates separate mappings of the same signal.
3. In **Incoming issues**, filter for human review. STD-103 matches competing rules. The first decision remains available even after a profile change. Selecting the issue checks it against the current profile.
4. In **Review**, choose an issue, select a proposed route and submit. An administrator can accept or reject a proposal. One pending proposal is allowed per issue. The history preserves prior decisions. Accepted corrections affect a later training run only for resolved examples in its training partition with the same route mapping. The simulator never resolves the five open examples. They remain open even after approval.

## Configure a project

Use the numbered links at the top of **Profile** to move between sections. Changes stay in one draft. You can switch to **YAML** and use **Check draft in the form** to verify edits before saving.

1. Choose the Jira fields that supply the issue text and the fields that identify its destination.
2. Check which historical issues will be available for training.
3. Map each route ID to the field values the destination expects.
4. Add [route descriptions](MODELS.md#route-descriptions) for the operator and local Qwen. Leave them blank to keep the existing IDs.
5. Add rules for cases that can be decided by field values.
6. Set how many similar issues to show and review the comment template.

On operational pages, expand **How to use this page** for a short walkthrough.

Use **Profile** to edit the issue type, ordered inputs, output fields and mappings. The first feature supplies the summary. Other features form the description. Keep target fields out of the inputs. Every route must supply a distinct combination of all configured output values. Use the list option for array fields. All conditions in a group must match. **Add OR group** provides another way to match a rule. An optional minimum model confidence requires agreement with the rule and a score at or above the threshold. Qwen has no such score, so a thresholded match requires human review. A match against an array tests membership. Conflicting routes go to review.

**Related issues** controls the result limit (1–50, default 5) and cosine similarity cutoffs (0–1). An empty route cutoff inherits the project cutoff. Leave both empty for the calibrated model default. A similarity score is not a probability. The template must include `{issues}` and can include `{route}`. An empty result produces no comment preview. Each line in `{issues}` contains the key, summary and similarity percentage. Results stay inside the project. A confident match restricts results to its route. A low-confidence Rust model review may show other routes at the raised cutoff, with no automatic comment. Set `search.jql` separately from `training_jql` and refresh the index. The local filter runs before the limit. Use `raised` and `raised_per_route` for the stricter cutoffs. With no labeled validation pairs the defaults are 0.50 and 0.75. An omitted raised cutoff rises to the normal cutoff if needed.

Use **YAML** to export the saved profile before editing. Import a single project, without the top-level profiles list used by the CLI. This optional block belongs next to the routes key in STD.

```yaml
search:
  limit: 3
  minimum: 0.45
  per_route:
    network: 0.60
  comment_template: "Related issues for {route} — {issues}"
```

Saving clears active, candidate and rollback selections and resets the routing policy. Retrain and verify the policy before relying on suggestions. A revision conflict means the server has newer data. Copy your draft, reload and reconcile the changes before saving.

## Train and maintain models

To use [Qwen in Compose](../ml/qwen.md#docker-compose), launch with `--demo --cuda` for NVIDIA or `--demo --qwen` for CPU. For a new host prepare the pinned weights first and add `--build`. In **Models** check **Qwen ready**. If the current bundle lacks Qwen, choose **Full Qwen comparison** and click **Train models**. This evaluates the local model on validation issues without changing its weights. Select **Activate** on the Qwen row, then check STD-102. Use **Roll back** to restore the previous version. The lab's Model dropdown is independent of the workspace.

When the server is down, use **Refresh status** and choose TF-IDF if necessary. Activate TF-IDF in all projects before switching back to the base deployment. The switch applies to one manual comparison. Scheduled training follows the installation setting.

**Models → Quick comparison → Train models** builds two CPU TF-IDF candidates in the standard Compose installation. The oldest floor(0.8 × eligible records) are used for training, the remainder for validation. STD has 16 eligible records in the default simulator, so 12 train and 4 validate. LAB has 24, giving 19 and 5. These small samples exercise the workflow. See [separate ML experiments](ML-RESULTS.md) for a larger synthetic comparison.

For a [hybrid run](MODELS.md#hybrid-classification), choose **Hybrid** and check the Word confidence threshold. Inspect validation results, then activate your first candidate manually. Each new training job replaces any pending candidate.

[Experiments](EXPERIMENTS.md) supports custom CPU training, cross-project trials and testing on later issues. Custom runs require manual activation even when standard training uses automatic activation.

### Model activation

The default is **Manual**. After the first activation, an installation admin can choose **Automatic** in **Models → Model activation**. Select Word TF-IDF or Char TF-IDF. Enter a minimum number of labeled validation examples, minimum accuracy and minimum macro F1. Both scores use fractions greater than zero and at most one. Choose **Save activation mode**. This affects future training only. An existing candidate stays pending.

Every threshold must pass for the selected model, including when a different model scores higher. Equality counts. Only training started by the installation admin or the scheduler can promote a model automatically. Training by an ML engineer or API token leaves a candidate for manual review. Qwen and LoRA still require manual activation.

For a disposable STD demo, start with Word TF-IDF active. Choose Char TF-IDF, five examples and 1 for both scores. Run training and inspect the rejection on four validation examples. Set the minimum to four, save and retrain to exercise the passing case on the original synthetic fixture. These values demonstrate control flow only. Validation metrics do not establish production performance.

**Roll back** restores one previous model and artifact. Rollback, manual activation and saving the project profile all reset the mode to Manual. Saving the profile also clears model selections. Refresh Models after a scheduled run to see its evaluation. Rebuild the similar-issue index for the new model if needed. Activation never enables routing, but an already enabled simulator policy can use the new model.

**Automation** has separate training and index tasks. Choose daily, weekly or a five-field numeric cron expression, enter an IANA zone such as Asia/Novosibirsk, preview five local occurrences, enable and save. Schedules start disabled. Sunday is 0. A manual run also works with the schedule disabled. Check Recent runs and refresh for new timed jobs. A missed series produces one catch-up run. A skipped clock minute is omitted and a repeated minute uses its first occurrence.

Activate a model before starting an index job. Select the [index update mode](#index-update-modes) independently for each project.

## Model quality

1. As admin or a project ML engineer, open **Models → Label related issues**. Pick a validation issue. Check earlier training examples that would help a reviewer resolve this issue. The editor offers examples from the same route. A shared route alone is insufficient evidence.
2. Click **Save labels**. Each save replaces the project label set. Refresh on a conflict. Changed text, route assignments or a changed chronological split invalidate the previous set. Stale labels are excluded from training. The pilot loads all eligible summaries when you open the editor.
3. **Train models** builds a candidate. It replaces any pending candidate. The [activation mode](#model-activation) controls promotion. Existing reports without the new fields remain readable. A minimum of four positive pairs across at least two validation queries enables similarity calibration. Otherwise the base cutoffs are 0.50 and 0.75. Review each route's effective cutoffs and sources.
4. Under **Model quality**, use **Inspect report** to switch between candidate and active results. Check that the dataset and label versions match before comparing. The workspace reports validation scores only. Calibration uses this split, so use a separate test for decisions about deployment.
5. The class table counts actual examples, suggestions after review thresholds and correct suggestions. Precision divides correct suggestions by suggestions, recall divides by actual examples. Coverage counts all suggestions divided by all queries. A dash means no denominator. The advisory test criterion requires 40 suggestions for the class and a lower bound of at least 90% for the 95% Wilson interval on precision. It never grants routing permissions.
6. Hit rate counts labeled queries with a relevant result, recall averages the fraction of marked references retrieved per labeled query, and mean reciprocal rank averages the inverse rank of the first relevant match. Empty results score zero. Queries without labels are excluded. Results measure the training history before live permissions or index filters. Qwen has classification metrics only.

The [offline benchmark](QUALITY.md) includes the held-out results. Avoid inferring production quality from synthetic examples.

## Review policy

Open **Review → Review policy** as admin. **Review all** initially sends every proposed correction to an administrator. **Review selected changes** requires a decision when any enabled condition matches. The first condition checks whether the proposed route changes the initial suggestion at or above the numeric threshold (initially 0.80). An unscored prediction cannot trigger it. The second checks for any earlier proposal on this issue, including a rejected one.

Other proposals in selective mode are accepted automatically. **Automatic approval** accepts every new proposal. Save and confirm before using either mode. A pending proposal still requires an administrator decision and prevents another submission for that issue. Accepted feedback does not edit Jira. Only resolved training rows with matching route mappings can use it in a future training run.

## Read analytics

**Analytics** groups currently visible issues by first arrival date. Choose 7, 30 or 90 calendar days including today in UTC. Select a metric and click a day to inspect incoming volume, confirmed accuracy and automation. Later edits can update earlier days. Compare initial route counts against the preceding period of equal length. Text statistics exclude records created before measurement support.

Coverage divides initial suggestions by completed issues. Automation divides issues with at least one successful write by completed issues. An automatic transfer is a successful dispatch. The queue spans all dates. Intake failures, uncertain or conflicting writes and failed scheduled jobs are counted separately.

Confirmed accuracy divides correct suggestions by confirmed issues, including confirmed cases sent to human review. Rows of the live matrix show confirmed routes. Columns show initial suggestions or human review. An accepted proposal overrides an inferred resolution. Closing an automatically filled issue without changing its route is insufficient evidence. Count each corrected issue once, even after multiple edits. Model versions include model matches and deferrals. Rule decisions appear separately.

Under **Estimated staff time saved**, admins can enter comparable average handling times in seconds before and after automation, sample sizes and a source. Include checking and correction time. The difference in means times the number of automatic transfers gives the estimate. A negative result indicates additional work. Without measurements the estimate is unavailable. Clearing measurements removes the estimate. All periods use the current measurements.

**Service health** shows live integration availability and scheduled jobs. On Linux with cgroup v2 it also shows average workspace CPU cores over a short sample and current memory. Other containers are excluded. When simulator visibility cannot be checked, issue figures are hidden until the service recovers. A database outage can prevent loading the entire page.

For trained CPU models the matrix compares validation labels (rows) with the top prediction before review thresholds (columns). The last column counts examples without a positive score. Precision divides true positives by predictions of the class. Recall divides true positives by actual examples of that class. F1 equals twice the true positives divided by the sum of those two denominators. A dash indicates a zero denominator. If a candidate exists, this view shows its bundle. Older bundles without per-class counts need another training run to populate the table.

## Manage access

Only the environment administrator can manage users, tokens, schedules and the audit log in the UI. Under **Access**, create a lowercase account, enter a password of at least 16 characters and select a role separately for each project. No access is the default. Changing roles or disabling an account invalidates its sessions.

| Role | Workspace tabs beyond Models and Analytics | Additional project permissions |
|---|---|---|
| Viewer | None | Read project details, statistics and stored results |
| Operator | Check issue, Processing, Review | Classify, search, inspect the inbox and propose corrections |
| ML engineer | Automation (index mode only) | Train, activate, roll back and change the index mode |
| Project admin | Profile, YAML | Edit the existing project configuration |
| System admin | All tabs | Provision projects, manage accounts and tokens, review corrections, inspect audit history, configure routing and control scheduled jobs |

All assigned roles can read the project, statistics and stored results. Only system admins can preview, change or start schedules. An ML engineer changing the index mode can pause scheduled reconciliation without editing the saved cron rule. The [API scope table](API.md) describes the separate token permissions.

Roles are independent. A project admin cannot grant access. For scripts, issue a token for the smallest project list and scope set you need. Copy its value once. Revoke it under Access when finished. See the [API guide](API.md) and [OpenAPI contract](openapi.json).

**Audit** filters events by project, category, text and UTC dates. Export downloads the filtered JSON history. Set ARIADNE_AUDIT_DAYS to a value from 1 through 36500 before launch to remove older audit events on startup and hourly. The default retains events indefinitely. This setting does not expire job history, model files, search snapshots, feedback or the intake ledger.

## Troubleshooting

- If the UI is unavailable, check the Docker Engine, the published ports and the health of the services using the [deployment guide](../deploy/README.md).
- If nothing is suggested, check for conflicting rules, missing inputs and an inactive model. An empty similar list can also mean no same-route example met the cutoff.
- If a run fails, verify that the profile still matches the simulator, that an index task has an active model and that the database and model volume were restored together. A failed job requires another manual run or the next scheduled occurrence.
- For real deployments review [pilot limitations](PILOT.md). This build accepts only the bundled simulator.

## Routes with little history

In **Models**, inspect the class table. Compare training rows against actual cases in the evaluation split. A route can have evaluation cases and no training data. With an active model, administrators can set **Training minimum per route (optional)** under automatic activation. Save the policy. If any configured route falls below the minimum, the current model stays active. Clear the field to remove this check.

When Qwen is ready, select **Qwen example limit per route** and run **Train models** to compare up to 1–8 distinct titles per route. This run requires manual promotion and excludes LoRA. Select **Installation default** to restore normal behavior. This changes examples in the prompt only. See the [synthetic study](ML-RESULTS.md#редкие-маршруты).

## Class discovery

In **Profile**, use **Preview history** as administrator. Inspect new combinations of the selected class fields. Add a class manually or exclude it. Restore a combination to allow it to appear again. Check exclusions before opting in on older projects. Legacy omissions have no recorded reason.

Under **New classes**, keep **Require approval** for manual control, choose **Add on next training run** for immediate inclusion at the next standard run, or **Add when minimum is met** for an inclusive count. The suggested minimum is 5. Save the profile before training. As with other profile edits, an explicit save clears model selection. Automatic discovery during training keeps the working model unless the activation policy promotes the candidate.

The administrator or scheduler must run standard training. Tuning, capped Qwen trials and ML engineer runs skip discovery. A failed training run, including an incompatible LoRA prompt, cannot commit new routes. All eligible resolved issues count before the validation split. Set a separate training minimum under Models to require actual training examples before automatic activation. Discovery does not configure transitions. A model rollback keeps the expanded catalog.

## Qwen retrieval

With local Qwen online, open **Models**, select **Full Qwen comparison** and enable **Retrieve similar examples for Qwen**. The initial setting is five examples per request. Choose 1–8 and select **Train models**. Inspect class quality and token counts, then compare the candidate against your baseline. Activation is manual. A separate static comparison uses **Qwen example limit per route** with retrieval off.

The saved model searches the training split by shared words. It sends at most the selected number of earlier titles and route IDs to local Qwen. If nothing overlaps it sends an empty example list. No adapter training takes place. The normal schedule retains its existing settings. Rebuilding the related-issue search index does not refresh these examples. Train a new candidate to change them. [Benchmark and limitations](../ml/qwen-scale.md).

## Data quality

Sign in as the local administrator. Open **Data quality** on a project with enough resolved history for training. The default queue shows unresolved findings. Use **All issues** and an issue key prefix to review unflagged data. Read both examples and check the requested action, affected service and route fields. A similarity score measures text overlap or embedding similarity. It cannot certify a label.

- **Approve label** acknowledges the original training label.
- **Correct label** substitutes a configured route in future training.
- **Quarantine** excludes the training row without moving the validation boundary.
- **Reset decision** restores the underlying label after accepted feedback.

Each action discards the candidate. Existing active versions and Jira stay unchanged. Review validation rows without editing them. If a changed ticket or mapping no longer matches an old decision, review the new content again. Review events are recorded in the model audit. The queue checks the original inputs, so a peer can already have an effective correction.

To measure a change, train once, review labels, and train again using the same profile, history and tuning. The comparison uses Char TF-IDF validation accuracy, looking back through up to 50 matching reports for a distinct dataset ID. It is hidden on stale or incompatible data. A small validation set cannot establish production quality.

## Large label scans

The basic installation checks words. Use the [E5 Compose override](../deploy/README.md#local-e5-review) for semantic review. Open **Data quality → Scan settings**. Word and E5 similarity thresholds are per project, range from 0.5 to 1 and default to 0.80 and 0.94. Higher thresholds make matches less frequent. Exact duplicate checks always run. Settings changes preserve candidates and model selection.

**Include local E5 matches** runs a manual scan. **Include E5 before training** is a separate opt-in for normal model training including scheduled runs. If enabled, missing weights or excessive row counts stop that training attempt. Disable the option to return to word-only checks. The quality panel in Models shows the pre-training counts for the selected report. Flagged means unresolved findings on the original rows. Counts include validation, reviewed includes quarantined. The report does not apply labels or authorize promotion.

Select individual training rows or all training rows on the current page. Choose a batch decision and check every requested action before applying it. High similarity can occur for opposite actions. Approval restores the underlying label even on previously corrected rows. Correction requires a common replacement different from each original route. One invalid row rejects the entire batch. Validation is read-only. Decisions discard the current candidate.

Up to 2,000 rows use exhaustive E5 comparison. Larger scans through 60,000 use approximate candidate search. The latest semantic result can be reused across pages while the source and thresholds are unchanged. Cold runs may take minutes. [Measurements and limitations](ML-RESULTS.md#масштабирование-проверки-меток).

## Pair review

Sign in as the local admin and open **Data quality**. Word matching works by default. Optionally run an E5 scan. Select a row with a matching example and choose **Compare pair with Qwen**, or **Review page with Qwen** for up to 40 candidates. This requires [local Qwen](../ml/qwen.md) and shares the training slot. Manual review remains available without it.

Check the requested action and resource on each side. For example, enabling and disabling invoice alerts concern the same object but require opposite actions. Different labels for the same intent deserve attention first. Even identical requests can belong to different teams. All candidates remain visible. Review project rules before confirming, correcting or quarantining any example.

Refreshing clears the advice. A disagreement between input orders or an oversized pair yields an unclear result. Analysis does not change training data or run automatically during training.

## Index update modes

Select **Automation → Search index → Index update mode**. The mode saves immediately. Save cron and time zone changes separately.

| Mode | Behaviour |
|---|---|
| Events and reconciliation (default) | Apply change and deletion events. Reconcile resolved history during intake cycles. Optionally add a schedule. |
| Events only | Apply changes and deletions by key. Use **Run now** to recover missed events. |
| Schedule only | Enable and save a schedule, or run a manual refresh. |
| Model activation only | Keep the current snapshot until the model changes. Automatic and manual refreshes are paused. |

Event updates require webhooks. They use current simulator data and never repeat initial classification. The first snapshot with a custom **Related issues JQL** filter needs a full refresh to cover earlier history. Use **Run now** after activation before switching to model activation only. An event received before that refresh updates only the affected item. Indexing an update still incurs a PostgreSQL JSONB snapshot write.

## Try independent profiles

Create PORT with components and ATLAS with three dependent fields. Use **Preview history** to inspect combinations. Export a saved profile in the YAML tab and import it into the same project. An option from another branch is invalid. Project-specific IDs belong to the simulator catalog.

The training filter and the related issues filter can differ. The priority/date preset is equivalent to `(labels = priority OR created >= 2025-01-05)`. Combine it with `AND issuetype = Incident`. The [local subset](API.md#project-setup) rejects references to other projects in every branch.

## First-line review walkthrough

Use a fresh CPU demo and synthetic examples only. Keep Jira writes disabled. The [automated walkthrough](RELEASE.md#browser-rehearsal) provisions its own temporary installation.

1. As **admin**, choose **New project → DESK** and preview the unfiltered history. Keep components as the class field. Name the net route `network` and the accounts route `billing`. Create the project.
2. In **Models**, choose **Train models** and activate **Char TF-IDF**. In **Access**, create a local account with **Operator** on DESK and no other grants. Use a unique password of at least 16 characters.
3. In **Jira simulator**, create an open issue with the synthetic summary `VPN connection times out`. Keep webhook delivery enabled. Wait for the first decision in **Incoming issues** and sign out.
4. Sign in as the operator. Open the issue from **Check issue → Incoming issues**. Check the original decision, current preview, and related examples. The operator can inspect models but cannot change the active model.
5. Choose **Suggest a correction**. Check the issue key and original route before choosing a proposed route. A historical example outside the inbox cannot receive feedback here. In this disposable exercise, submit `billing` as a deliberately incorrect proposal to test the review gate.
6. Sign out and sign back in. **Review → Change history** shows the pending proposal. Only one proposal can await review per issue. As admin, open **Review** in DESK and reject this incorrect proposal. Check that the first decision still points to `network`.

Review all is the initial policy. Selective review can flag a changed high-confidence prediction or a repeat submission, including a previous rejection. If neither condition applies, the proposal is accepted automatically. Changing policy does not reprocess pending proposals. [Review policy](#review-policy) explains the threshold. Feedback stays in Ariadne. It never writes to Jira. An approved label can affect later training only after resolution, with a matching route mapping and placement in the training split.

## Inspect a profile change

As the system admin, open **Audit**, select the settings category and apply the filter. Expand a save event. The entry identifies the actor, revision and sections that changed. **No profile changes** means the same profile was saved again. Older entries lack section history. Export the filtered JSON to inspect the recorded section keys. These entries cannot reconstruct old profile values. See the [backup drill](../deploy/BACKUP.md#operational-checks).
