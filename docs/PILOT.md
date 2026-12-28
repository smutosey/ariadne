# Local pilot

Use a disposable Linux environment with Docker Compose and synthetic data. The simulator lets you practice a decision without contacting a Jira instance.

## Walk through a shift

1. From the repository root, run `bash deploy/compose.sh --build --demo`. Follow the [local credential instructions](../deploy/README.md#local-credentials) and sign in to the [workspace](http://127.0.0.1:8787/workspace) as admin.
2. Check STD-101 in STD and LAB-101 in LAB. Expect the network route with a standard components field in STD and the remote route with two custom fields in LAB.
3. Filter **Incoming issues** for human review. STD-103 matches competing rules. Compare the recorded decision with a fresh check under the current profile.
4. Use the [duty desk](DUTY-DESK.md) to defer and restore a simulated issue. Inspect the proposed fields before confirming a route.
5. [Train a candidate](GUIDE.md#train-and-maintain-models) and compare validation results before activation. Review [routing and retrieval quality](QUALITY.md) separately. Keep manual promotion for the pilot.
6. Stop the stack with `bash deploy/compose.sh --stop`.

## Repeat the checks

For the browser rehearsal, install Chrome and the frontend dependencies. See the [deployment guide](../deploy/README.md) for the test environment.

~~~bash
npm ci --prefix frontend --no-audit --no-fund
python3 -B deploy/check_release.py --journey
~~~

Use `--smoke` instead of `--journey` for the shorter check. The [load results](LOAD.md) describe a separate synthetic run.

## Before connecting Jira

Review [connection settings](CONNECTIONS.md), [identity configuration](KEYCLOAK.md) and [backup and recovery](../deploy/BACKUP.md). Keep external connections out of the rehearsal. Even read-only access can fetch issues through background polling. Simulator results provide no evidence of live permissions, workflow compatibility or production performance.
