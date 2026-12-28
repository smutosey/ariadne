# Offline backup and restore drill

Use Linux, Python 3.11 or newer and Docker Compose with the local images built for the same Ariadne revision. These scripts orchestrate Docker and PostgreSQL utilities already in the [Compose installation](../compose.yaml). They do not add a runtime service. Run from the repository root with a local Docker context. Use an isolated synthetic installation for drills.

## Capture

Choose an existing, running project with one workspace, one database and one fixture. Verify its name and schedule downtime. Pause external writers and administrators during the operation. The backup needs enough space in the database container for a temporary custom-format dump and on the host for the complete backup.

```bash
source_project=ariadne-drill
backup=.local/drill-001
python3 -B deploy/backup.py --project "$source_project" --directory "$backup"
docker ps --filter "label=com.docker.compose.project=$source_project" --format '{{.Names}} {{.Status}}'
```

[backup.py](backup.py) requires a new directory. It stops workspace and fixture, keeps PostgreSQL online for pg_dump, verifies the archive table of contents, copies model artifacts and simulator state, and checks active, pending and previous model references. A simulator with no persisted changes can have an empty state directory. Both stopped containers are restarted in a finally block. Wait for healthy status before resuming work. If the shell itself was interrupted, check the source containers and restart any stopped services with the original configuration.

The final manifest contains hashes of db.dump, models and simulator files. A missing manifest marks an incomplete capture. Store a trusted copy of the manifest separately. SHA-256 checks detect accidental changes only if the manifest is trusted. The files are unencrypted. Restrict access to the private backup directory. The dump includes password hashes, token digests, history, index content and audit records. Never commit or distribute these files. Docker images, credentials, external model weights and LoRA adapters are separate dependencies.

## Restore to a new project

Use the [credential setup](README.md) to supply ARIADNE_DB_PASSWORD and ARIADNE_ADMIN_PASSWORD through the environment. The restored database can use a fresh database password because the dump is logical. Use a new webhook secret if webhook intake is needed. Leave ARIADNE_AUDIT_DAYS unset to avoid pruning during the drill.

```bash
target_project=ariadne-restore-drill
export ARIADNE_RESTORE_PORT=18889
python3 -B deploy/restore.py --project "$target_project" --directory "$backup" --port "$ARIADNE_RESTORE_PORT"
docker compose -p "$target_project" -f compose.yaml -f deploy/restore.yaml ps
```

[restore.py](restore.py) verifies the file set and hashes before creating resources. Use a trusted backup and an unused project name and port. Keep the backup unchanged throughout the operation. Allow temporary disk space for the larger of the models and simulator directories. The restore sends each directory as an archive over standard input so the container user can populate its own volume without direct host access. The target must have no existing project containers, networks or volumes. Do not start another deployment under that name during the restore. A failed operation may leave a partial target. Keep it stopped for inspection and retry with a different unused project name.

The restored installation starts with a new routing epoch, both routing switches off, no scheduled execution, index polling off, and copied API tokens expired. Outstanding schedule runs become failed. An audit event records the restore. Local user accounts and review policy are retained. The intake worker can still read simulator events. Keep the installation on loopback. The [port override](restore.yaml) starts the CPU workspace only. If a selected model requires a separate Qwen or LoRA service, provision the matching dependency before validating inference.

Check the restored project revision, model selections, an expected prediction, review history, a known simulator issue and the disabled routing switches. Verify the backup.restored audit entry. Decide separately whether to re-enable scheduling, index polling and routing or issue replacement API tokens.

Stop the drill while retaining its volumes using the same port variable and project name.

```bash
docker compose -p "$target_project" -f compose.yaml -f deploy/restore.yaml down
```

## Operational checks

Run the following from the repository root with Python 3.11+, Node.js, Chrome, Docker Compose and the local PostgreSQL image available. Use a local Docker context. The build updates the local CPU and simulator image tags.

```bash
npm ci --prefix frontend --no-audit --no-fund
docker build --target workspace -t ariadne:local .
docker build --target fixture -t ariadne-jira-fixture:local .
python3 -B deploy/check_operations.py
```

The [runner](check_operations.py) provisions a pair of disposable Compose projects on loopback with generated credentials. It runs the [role matrix](check_roles.py), [profile audit](check_audit.py) and [Chrome checks](../frontend/tests/roles.mjs). No external Jira or existing project is required. The source fixture injects a synthetic extra field into issue and search responses and webhook deliveries.

The drill inspects a plain SQL dump, model files, selected responses, workspace logs, YAML and audit exports. It checks the restored database after loading the compressed dump. It compares feedback, original decision, profile audit entries and model filenames. It also checks that the original token no longer works, the test schedule is disabled, the index is frozen and routing writes are disabled. The runner removes its own temporary projects and volumes on exit. The marker check covers the exercised paths only. It does not inspect physical database pages or establish secure erasure.
