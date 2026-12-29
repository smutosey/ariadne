# Ariadne

**Jira triage for first-line support teams.** Ariadne suggests a route for each incoming issue, shows similar resolved requests and flags conflicting rules for human review. Each project defines its own fields, routing rules and history filters.

[Run the demo](#run-the-demo) · [Operator guide](docs/DUTY-DESK.md) · [Documentation](docs/README.md) · [Changelog](CHANGELOG.md) · [API](docs/API.md) · [На русском](docs/QUICKSTART.ru.md)

[Set up classification](docs/MODELS.md) with a CPU model or let local Qwen review uncertain predictions. Compare both on project history before activation.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/duty-dark.png">
  <img src="docs/images/duty-light.png" alt="Ariadne duty desk with the incoming queue and a selected issue ready for review">
</picture>

View a synthetic duty desk example in [light](docs/images/duty-light.png) or [dark](docs/images/duty-dark.png) mode.

> **Local preview** · Start with synthetic issues in the bundled Jira simulator. Live Jira compatibility is unverified. The duty desk and automatic routing work only with the simulator. Writes are disabled by default.

## Run the demo

On Linux, install Bash 5, GNU coreutils, Docker Engine and the Docker Compose plugin with support for `!reset`. Run this command from the repository root.

```bash
bash deploy/compose.sh --build --demo
```

The first build downloads images and dependencies. The CPU demo runs without a GPU, a Jira account or model weights. The launcher prompts for [three distinct credentials](deploy/README.md#local-credentials). Keep them in a password manager for future starts.

- **Admin password** — at least 16 characters.
- **Database password and webhook secret** — two independent random values, each at least 32 hexadecimal characters.

Open the [workspace](http://127.0.0.1:8787/workspace) and sign in as **admin**. The [Northstar lab](http://127.0.0.1:8788/) runs separate model experiments. Keep both services on loopback.

### One label, two projects

Select a project, open **Check issue** and enter the corresponding key. The [bundled profiles](examples/contracts/profiles.yaml) map the same `vpn` label to different fields.

| Project | Issue | Expected decision | Proposed fields |
| --- | --- | --- | --- |
| STD | `STD-101` | `network` | `components` → `net` |
| LAB | `LAB-101` | `remote` | `customfield_101` → `access`, `customfield_102` → `tunnel` |
| STD | `STD-103` | Human review | Competing rules prevent a single choice |

These examples exercise rules. To try a manual handoff, [create a fictional request](docs/GUIDE.md#simulate-a-jira-issue) in **Jira simulator** and open **Duty desk**. Choose a route and inspect the proposed field values. The [dispatch walkthrough](docs/DUTY-DESK.md#prepare-a-local-exercise) explains the permissions needed to confirm it. Built-in examples are read-only.

Stop with `bash deploy/compose.sh --stop`. Restart with `bash deploy/compose.sh --demo` and the same credentials. Stopping retains the database, simulator and model volumes. See [troubleshooting](docs/GUIDE.md#troubleshooting) and [backup and restore](deploy/BACKUP.md).

### Image and model options

For an unreleased checkout, use the local source build. Compose and Helm default to versioned GHCR images. Git tag `v0.2.0` maps to image tag `0.2.0`. The launcher keeps source builds under separate local tags. With GHCR access, use [registry mode](deploy/README.md#registry-images) for a prebuilt installation on Linux amd64. The [model guide](docs/MODELS.md) explains where training runs, how to mount E5 and Qwen, and what the workspace saves.

## Adapt the workflow

| Goal | Start here |
| --- | --- |
| Map one field or several dependent fields | [Add a project](docs/GUIDE.md#add-a-project) and [transfer configuration as YAML](docs/CONNECTIONS.md#transfer-configuration). |
| Find related tickets | [Configure search](docs/GUIDE.md#configure-a-project) and preview the comment. Empty results produce no comment. |
| Evaluate a model | [Compare candidates](docs/EXPERIMENTS.md) against the Rust TF-IDF baseline. [Local Qwen](ml/qwen.md) and [E5](deploy/README.md#local-e5-review) are optional. |
| Improve labels | [Review disputed examples](docs/GUIDE.md#data-quality) and [measure outcomes](docs/GUIDE.md#read-analytics). Synthetic scores cannot predict accuracy on your queue. |
| Test access controls | [Assign project roles](docs/GUIDE.md#manage-access) or try [Keycloak and five local OIDC accounts](docs/KEYCLOAK.md). |

## Integration boundaries

The [Rust backend](backend/src/main.rs) serves a [Svelte and TypeScript workspace](frontend/src). PostgreSQL stores operational state. The [connection guide](docs/CONNECTIONS.md#bind-a-project) describes external project reads, including background polling. External project workflows are read-only. A separate [manual edit tool](docs/CONNECTIONS.md#write-controls) can update an issue when explicitly enabled. The [local contract check](docs/JIRA-CONTRACT.md) exercises synthetic REST responses.

## Kubernetes

For a private cluster, see the [Helm chart](charts/ariadne/README.md) for image preparation, required secrets and installation. Start with the Compose demo to try the workflow locally.

## Contributing and license

[Contributing](CONTRIBUTING.md) · [Security policy](SECURITY.md) · [Changelog](CHANGELOG.md)

Ariadne is licensed under the [Apache License 2.0](LICENSE). Third-party components retain their own licenses. See the [dependency inventory](docs/dependencies.tsv) and [frontend notices](frontend/public/THIRD-PARTY-NOTICES.txt). Model weights and adapters are not included.
