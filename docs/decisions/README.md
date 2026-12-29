# Architecture decisions

These records explain constraints that affect contributors. Numbers are stable identifiers. Keep accepted decisions available when a later record supersedes them.

| Record | Decision |
| --- | --- |
| 026 | [Localize the workspace independently of ticket text](026-localization.md) |
| 028 | [Use Rust for the core](028-runtime.md) |
| 045 | [Share the intake queue](045-simulator-intake.md) |
| 046 | [Preserve the first decision](046-shadow-processing.md) |
| 047 | [Gate simulator writes](047-simulator-routing.md) |
| 049 | [Keep corrections separate from outcomes](049-analytics-feedback.md) |
| 064 | [Separate Jira connection checks from simulator workflows](064-jira-connections.md) |
| 065 | [Pin a Jira connection when creating a project](065-project-source.md) |
| 066 | [Separate operator dispatch from automatic routing](066-duty-desk.md) |
| 067 | [Separate source review from publishing](067-source-release.md) |
| 068 | [Escalate uncertain Word TF-IDF predictions to local Qwen](068-hybrid.md) |
| 069 | [Describe routes in the project profile](069-route-metadata.md) |
