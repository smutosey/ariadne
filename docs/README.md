# Ariadne documentation

Start with the [CPU demo](../README.md#run-the-demo) or the [Russian quick start](QUICKSTART.ru.md). The workspace runs against a local simulator. Use only fictional issues, including in browser sessions and bug reports.

## Follow a ticket

1. [Create a request](GUIDE.md#simulate-a-jira-issue) and leave event delivery enabled. Watch the first result appear in **Incoming issues**.
2. [Review the suggestion](GUIDE.md#first-line-review-walkthrough). Check the proposed fields and related issues. Record a correction if the destination is wrong.
3. [Inspect processing](GUIDE.md#shadow-mode-and-recovery) for a missed event or failed job. A fresh check uses the current profile. The original decision remains available.
4. [Review corrections](GUIDE.md#review-policy) before reusing them. [Compare time periods](GUIDE.md#read-analytics) to see how the queue changed.

## Configure a project

| Goal | Start here | Check your work |
| --- | --- | --- |
| Check Jira access | [Connections](CONNECTIONS.md) | [Local simulator](CONNECTIONS.md#try-it-on-the-simulator) |
| Map one field or a combination | [Project setup](GUIDE.md#add-a-project) | [Example YAML profiles](../examples/contracts/profiles.yaml) |
| Change filters or rules | [Profile settings](GUIDE.md#configure-a-project) | [Impact preview](GUIDE.md#inspect-a-profile-change) |
| Handle rare routes | [Limited history](GUIDE.md#routes-with-little-history) | [Class discovery](GUIDE.md#class-discovery) |
| Keep similar issues current | [Index updates](GUIDE.md#index-update-modes) | [Simulator routing](GUIDE.md#routing-in-the-simulator) |
| Grant a teammate access | [Roles and accounts](GUIDE.md#manage-access) · [Keycloak](KEYCLOAK.md) | [Operational checks](../deploy/BACKUP.md#operational-checks) |

## Evaluate a model

Begin with [training](GUIDE.md#train-and-maintain-models) and [validation](GUIDE.md#model-quality). Compare candidates on the same examples in [Experiments](EXPERIMENTS.md). Inspect [label conflicts](GUIDE.md#data-quality) before drawing conclusions. [Activation](GUIDE.md#model-activation) starts in manual mode.

- [Northstar](../examples/northstar/README.md) provides a fictional service desk. The [blind set](../examples/blind/README.md) is reserved for evaluation. The [smaller multilingual sample](../examples/synthetic/README.md) checks the pipeline.
- [E5](../deploy/README.md#local-e5-review) supports semantic review. Start with a [label scan](GUIDE.md#large-label-scans) and inspect [candidate pairs](GUIDE.md#pair-review).
- [Qwen setup](../ml/qwen.md) covers local inference. Compare [retrieved examples](GUIDE.md#qwen-retrieval) with [fixed examples](../ml/qwen-scale.md) before considering [adapter training](../ml/LORA.md).

## Operate and develop

[Compose](../deploy/README.md) · [Backups](../deploy/BACKUP.md) · [Recovery drills](../deploy/README.md#reliability-drills) · [Troubleshooting](GUIDE.md#troubleshooting) · [Security](../SECURITY.md)

[API guide](API.md) · [OpenAPI](openapi.json) · [Jira contract checks](JIRA-CONTRACT.md) · [Contributing](../CONTRIBUTING.md) · [Translations](TRANSLATING.md) · [Release procedure](RELEASE.md)

### Offline routing lab

Use the [pinned Rust toolchain](../rust-toolchain.toml) and a native linker. From the repository root, evaluate the sample, train a model and serve it locally. Choose a fresh path for the model. The lab runs independently of PostgreSQL. Stop the workspace first if it occupies port 8787.

```sh
cargo run --release --locked -- evaluate examples/northstar
cargo run --release --locked -- train examples/northstar demo-model.json
cargo run --release --locked -- serve demo-model.json
```

Open [the lab](http://127.0.0.1:8787/). Only load trusted local snapshots. For a CLI prediction, pass a JSON object with summary and description on standard input to `predict demo-model.json`.

### Project documentation

[Architecture decisions](decisions/README.md) · [Evaluation results](ML-RESULTS.md) · [Project plan](PLAN.md) · [Kubernetes](../charts/ariadne/README.md)
