# Local load measurements

The [Compose drill](../deploy/check_load.py) replayed synthetic webhooks against a local simulator with polling disabled. Two workers used PostgreSQL, Word TF-IDF and rules on CPU. STD started with 50,000 closed issues split into 40,000 training and 10,000 validation rows. A new candidate trained during each batch. The second batch kept the first 100 issues.

| Batch and report | Submission, s | Decision p50 / p95 / max, s | Confirmation p50 / p95 / max, s | Confirmed within 15 s | Workspace peak, MiB |
|---|---:|---|---|---:|---:|
| [100](load-100.json) | 29.281 | 0.108 / 0.355 / 2.934 | 0.874 / 2.578 / 4.046 | 100/100 | 1,430.4 |
| [200](load-200.json) | 57.000 | 0.133 / 0.362 / 3.671 | 1.022 / 2.324 / 4.606 | 200/200 | 1,673.8 |

PostgreSQL timestamps measure time from `received_at` to `completed_at` for decisions and to `routed_at` for confirmations. The drill checks the applied state, expected component, comment and simulator version 2. Percentiles use nearest rank. Memory peaks are cumulative over the container lifetime.

Follow the [reliability drill instructions](../deploy/README.md#reliability-drills) to reproduce. These short batches reuse [issue templates](../examples/jira/mock.py). They do not measure classification quality, sustained capacity, Qwen latency or a live Jira installation.
