# Ariadne local workspace

The [Compose project](../compose.yaml) starts the Rust workspace with PostgreSQL 18 and a [local Jira simulator](../examples/jira/mock.py). It uses the [STD and LAB profiles](../examples/contracts/profiles.yaml) and local TF-IDF. Python runs only the simulator using its standard library. The workspace needs no Python ML stack, cloud account or model download. This is a local pilot using synthetic data. Keep it off public networks.

## Linux quick start

Install Bash 5, GNU coreutils, Docker Engine and Docker Compose with support for `!reset`. Prepare [three distinct credentials](#local-credentials) in a password manager before the first run. The [launcher](compose.sh) reads exported variables or prompts with input hidden. It does not save credentials or load a project .env file. Use the same values for subsequent starts.

~~~bash
bash deploy/compose.sh --build --demo
# After testing, stop the project and keep its volumes
bash deploy/compose.sh --stop
# Restart with local images only
bash deploy/compose.sh --demo
~~~

Sign in as **admin** at [the workspace](http://127.0.0.1:8787/workspace). The [workspace guide](../docs/GUIDE.md) covers the first review. Keep project name `ariadne` for direct Compose commands.

| Option | Effect |
| --- | --- |
| `--pull` | Download the selected registry images, then start with no local image builds. |
| `--registry` | Restart with locally cached registry images only. |
| `--build` | Pull required server images and build local services. Requires network access on a fresh machine. |
| `--keycloak` | Enable [OIDC and five local test accounts](../docs/KEYCLOAK.md) after one-time setup. |
| `--demo` | Include the separate [Northstar lab](http://127.0.0.1:8788/). |
| `--isolated` | Publish loopback ports through [inbound relays](#isolated-verification). |
| `--qwen` | Verify and use the pinned local [Qwen model](../ml/qwen.md). |
| `--cuda` | Enable Qwen with the CUDA server image. |
| `--lora` | Enable Qwen and verify the [adapter manifest](../ml/LORA.md) and files. |
| `--e5` | Verify the two local files for [semantic review](#local-e5-review). |
| `--stop` | Stop the whole ariadne project including optional services. No credentials or model files required. |

Repeat the same service options on each start. For local builds omit `--build` on restart. For registry images change `--pull` to `--registry`. Stop before changing layouts.

### Registry images

For private packages, sign in with `docker login ghcr.io` using an account with package access and a classic personal access token with `read:packages`. Enter the token at the password prompt. To run without registry access, use the source build above. Start from the matching release checkout. The launcher still needs the Compose files, credentials and any optional [model files](../docs/MODELS.md).

~~~bash
bash deploy/compose.sh --pull --demo
bash deploy/compose.sh --stop
bash deploy/compose.sh --registry --demo
~~~

The [base Compose file](../compose.yaml) defaults to `ghcr.io/smutosey/ariadne:0.2.0` for the CPU workspace and lab and `ghcr.io/smutosey/ariadne-jira-fixture:0.2.0` for the simulator. Adding `--e5` selects `ghcr.io/smutosey/ariadne:0.2.0-e5` for the workspace. The lab keeps its CPU image. PostgreSQL and optional Qwen inference run from upstream images. This release supports Linux amd64 images. For restricted packages, authenticate Docker to GHCR before pulling.

The [registry override](registry.yaml) removes build targets for both registry launcher modes. Direct Compose commands use release tags by default and keep the no-pull policy. Use `docker compose --profile demo config --images` to check names without printing credentials. Prepare images before starting. The launcher selects local tags for `--build` and subsequent starts without image flags. It ignores custom image variables in both modes.

### Full local stack

Start with the CPU demo above. For GPU inference, install the [NVIDIA Container Toolkit](https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/install-guide.html) and check that Docker can use the GPU. Prepare [Qwen](../ml/qwen.md#docker-compose), the [three adapters and manifest](../ml/LORA.md) and [E5 files](../ml/README.md#preparation) under `.local/`. The E5 files must be readable by the container user with UID 10001. Keep their parent directory private.

From the same checkout, reuse the CPU demo credentials. Stop the previous layout before starting the isolated one.

~~~bash
bash deploy/compose.sh --stop
bash deploy/compose.sh --build --demo --isolated --e5 --cuda --lora
docker ps --filter label=com.docker.compose.project=ariadne
curl -fsS -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8787/health
curl -fsS -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8788/health
~~~

Both probes should return HTTP 200. Only the two inbound relays should publish ports. The lab benchmarks Qwen before becoming ready. Check **Models** in the workspace and the model selector in the lab. Enabling the server preserves the current workspace model. On subsequent manual starts, omit `--build` and keep all other flags.

## Intake settings

Set ARIADNE_WEBHOOK_SECRET for both the simulator and workspace. The launcher skips this credential in poll mode. Never copy it to a profile or publish the fixture port.

ARIADNE_INTAKE_MODE accepts `hybrid` (default), `webhook` and `poll`. Hybrid mode falls back to polling when no secret is configured. Webhook-only mode requires the secret. The fixture delivers events to the workspace on the internal service address. No internet access is required.

For acceptance testing, use a fresh disposable CPU stack with a webhook secret, the supplied simulator and no prior issue mutations. Set ARIADNE_TEST_PORT to the workspace port. Run these checks from the repository root with the local test administrator password supplied via ARIADNE_ADMIN_PASSWORD.

~~~sh
python3 -B -m unittest discover -s examples/jira
python3 -B deploy/check_simulator.py
node frontend/tests/simulator.mjs
~~~

These checks modify STD and LAB. Use a separate installation for the project setup suite.

## Optional Qwen

See [container setup](../ml/qwen.md#docker-compose) and [model selection](../docs/GUIDE.md#train-and-maintain-models). The Qwen server needs a local model file and a pre-pulled CPU or CUDA image. It has no published port. With direct Compose commands, use the same overrides during shutdown. The launcher includes the Qwen service definition during shutdown so it can also stop the inference server.

## Local credentials

Use Docker Compose with the docker compose command and run commands from the repository root. Set these variables on both the build and runtime hosts before invoking Compose. The build host may use separate temporary values. Credentials are runtime environment settings and are not passed as build arguments.

- ARIADNE_ADMIN_PASSWORD authenticates the local admin account. Use a unique password with at least 16 characters.
- ARIADNE_DB_PASSWORD is embedded in the database URL. Generate a random password with at least 32 hexadecimal characters.
- ARIADNE_WEBHOOK_SECRET authenticates simulator events. Generate an independent random value with at least 32 hexadecimal characters.

Store these values in a local password manager. For direct Compose commands, load them in a dedicated Bash session without putting them in shell history.

~~~bash
read -rsp 'Admin password: ' ARIADNE_ADMIN_PASSWORD && echo
read -rsp 'Database password: ' ARIADNE_DB_PASSWORD && echo
read -rsp 'Webhook secret: ' ARIADNE_WEBHOOK_SECRET && echo
export ARIADNE_ADMIN_PASSWORD ARIADNE_DB_PASSWORD ARIADNE_WEBHOOK_SECRET
export COMPOSE_PROJECT_NAME=ariadne
~~~

**Reuse the database password for the existing volume.** Generating a new value at every launch will break authentication. Changing the environment alone does not rotate an initialized database password. Avoid printing the resolved configuration. Users with access to the Docker daemon can read container environment variables.

## Prepare images

For direct Compose commands, set these image variables in every shell on both the build and offline hosts before the following steps. Without them, a direct build would tag local images with the release names. Offline [restore](BACKUP.md) defaults to these two local CPU tags and also accepts explicit image references for cached releases.

~~~sh
export ARIADNE_WORKSPACE_IMAGE=ariadne:local
export ARIADNE_FIXTURE_IMAGE=ariadne-jira-fixture:local
export ARIADNE_E5_IMAGE=ariadne:local-e5
~~~

On a networked build host with the same target architecture, fetch the base images and dependencies during preparation.

~~~sh
docker compose config --quiet
docker image pull postgres:18-bookworm
docker compose build workspace fixture
docker image save --output ariadne-local.tar ariadne:local ariadne-jira-fixture:local postgres:18-bookworm
~~~

Transfer the image archive and compose.yaml to a fresh directory on the offline host. Run the remaining commands there, with credentials set. When running on the original build host, skip the image transfer and load. The [build allowlist](../.dockerignore) limits the build context to sources, manifests, notices and designated synthetic fixtures.

## Start and verify

~~~sh
docker image load --input ariadne-local.tar
docker compose up -d --no-build --pull never
docker compose ps
~~~

Open [the workspace](http://127.0.0.1:8787/workspace) and sign in as admin. The root URL redirects here. Check the STD and LAB projects, train a model and verify that it remains available after stopping and starting the stack. For diagnostics use docker compose logs workspace. A missing image should cause offline startup to fail.

The database and simulator have no published host ports. Compose waits for both health checks before starting the workspace. The Rust process runs as UID/GID 10001 with a read-only root filesystem. A fresh models volume inherits the writable /app/models directory. PostgreSQL uses a separate volume at [the parent directory required by the PostgreSQL 18 image layout](https://github.com/docker-library/docs/blob/master/postgres/README.md#pgdata). The simulator stores synthetic issues in a third volume named simulator. Keep all three volumes together when backing up or restoring. Reusing an old database with a fresh simulator may cause issue key collisions. The database uses the image's bootstrap role for this isolated pilot. Use a separate least-privilege application role and secure transport before any shared deployment.

## Optional Northstar lab

~~~sh
docker compose --profile demo up -d --no-build --pull never lab
~~~

Open [the lab](http://127.0.0.1:8788/) to explore [Northstar](../examples/northstar/README.md). It runs a separate process, uses its own network, receives no workspace credentials and mounts neither volume. Compose still requires the variables above when parsing the file.

Stop all services without removing their persisted data.

~~~sh
docker compose --profile demo down
~~~

Keep the same Compose project name and directory across restarts. Do not pass -v when stopping if the data must be retained.

## Verification

Use an isolated database and the supplied synthetic simulator. With the fixture running on port 8790 and ARIADNE_TEST_DATABASE_URL pointing at a separate test database, run the integration suite from the repository root.

    cargo test --workspace -- --ignored --skip d4_retrieval --test-threads=1

For browser tests install the frontend development dependencies and Chrome. The workspace test changes the STD profile, trains twice, activates two candidates and rolls back. The default test ports are 8788 for the native workspace and 8787 for the native lab. For Compose set ARIADNE_TEST_PORT to 8787 and ARIADNE_LAB_PORT to 8788. Set ARIADNE_ADMIN_PASSWORD in the workspace test environment.

    npm --prefix frontend run test:workspace
    npm --prefix frontend run test:lab

The [API smoke check](check_workspace.py) also needs operator and viewer accounts. For a native test instance set ARIADNE_OPERATOR_PROJECTS to STD and ARIADNE_VIEWER_PROJECTS to LAB. Set ARIADNE_OPERATOR_PASSWORD and ARIADNE_VIEWER_PASSWORD to distinct temporary values, each at least 16 characters, for both the application and test process. Run python3 deploy/check_workspace.py. When ARIADNE_QWEN is set to 1, the check also trains LAB and activates Qwen. Never run these checks against a live instance.


## Isolated verification

After [preparing images and setting local tags](#prepare-images), use an unused Compose project name and free ports. The [override](isolated.yaml) places the workspace, lab, database and simulator on internal networks. Inbound Python relays have separate bridge networks, fixed destinations and no application secrets. Only the relays publish loopback ports. Host-wide internet filtering is outside the scope of this test.

    docker compose -p ariadne-offline -f compose.yaml -f deploy/isolated.yaml --profile demo up -d --wait --no-build --pull never
    docker compose -p ariadne-offline -f compose.yaml -f deploy/isolated.yaml exec -T workspace cat /proc/net/route

Check that the routing table has no default route. On this disposable stack, run the browser checks above, then the [product test](check_product.py) using Python 3.10+ and ARIADNE_TEST_PORT=8787. The test edits the STD schedule, runs jobs, creates and disables a synthetic account, revokes a token and approves a proposal. Allow at least one full minute for a real scheduled occurrence.

    python3 deploy/check_product.py
    docker compose -p ariadne-offline -f compose.yaml -f deploy/isolated.yaml --profile demo down

## Back up and restore

Follow the [offline backup and restore drill](BACKUP.md) to capture PostgreSQL, model files and simulator state together. Restore into a new Compose project with routing writes disabled.

## Verify processing

Use fresh disposable CPU volumes and hybrid intake with a webhook secret. Set ARIADNE_TEST_PORT and ARIADNE_ADMIN_PASSWORD as for the other acceptance tests. Run in this order.

~~~sh
python3 -B deploy/check_processing.py
node frontend/tests/processing.mjs
~~~

The API scenario changes STD routing fields and creates synthetic issues. The browser scenario relies on these decisions and modifies LAB. Start a separate disposable instance for the other suites. Database schema 3 keeps existing decisions outside shadow metrics. Back up the database, simulator and models together before upgrading.

## Verify project setup

Use a fresh disposable CPU Compose stack with the synthetic simulator. Set ARIADNE_TEST_PORT to the workspace port and pass the local administrator password through ARIADNE_ADMIN_PASSWORD. Install frontend dependencies and Chrome. Run these commands from the repository root in order.

~~~sh
python3 -B deploy/check_setup.py
node frontend/tests/setup.mjs
node frontend/tests/workspace.mjs
~~~

The API check creates DESK. The browser check creates OPS, merges and excludes classes, adds a manual class, configures OR groups and trains the CPU models. The existing workspace suite also mutates STD and LAB. Use a new disposable database for each run.

## Simulator routing acceptance

Use separate disposable CPU Compose installations with fresh volumes for each scenario. Enable hybrid intake with a webhook secret, set ARIADNE_TEST_PORT to the workspace port and pass ARIADNE_ADMIN_PASSWORD through the environment. Keep the two default projects without active models. Run from the repository root.

- `python3 -B deploy/check_routing.py` changes the LAB profile, trains STD, changes routing policies and tests audience checks.
- `node frontend/tests/routing.mjs` requires Chrome and installed frontend dependencies. It temporarily enables simulator writes and leaves an enabled LAB policy behind the global stop.

Never use these scripts against a shared installation. The [routing decision](../docs/decisions/047-simulator-routing.md) describes the recovery boundary.

## Quality acceptance

Use a fresh disposable CPU installation with default profiles and the same test port and password variables as above. Run `python3 -B deploy/check_quality.py` followed by `node frontend/tests/quality.mjs`. These scripts create synthetic history, replace relevance labels, train candidates and change the active STD model. The [quality guide](../docs/GUIDE.md#model-quality) explains the metrics.

## Analytics and feedback acceptance

Use a fresh disposable hybrid CPU simulator with webhook intake enabled and no trained models or feedback. Set ARIADNE_TEST_PORT and ARIADNE_ADMIN_PASSWORD for that installation. Run these commands in order from the repository root. They change feedback policies, temporarily enable simulator writes, populate synthetic history and edit handling-time samples.

```bash
python3 -B deploy/check_review.py
python3 -B deploy/check_analytics.py
node frontend/tests/analytics.mjs
node frontend/tests/measurements.mjs
```

The Chrome tests need the installed frontend dependencies. See [the operating guide](../docs/GUIDE.md#read-analytics).

## Reliability drills

Set ARIADNE_IMPORT_WORKERS to 1–8 (default 2) before creating the workspace. Each import worker rotates between projects. Training runs separately.

Use a fresh Bash session with new ARIADNE_DB_PASSWORD, ARIADNE_ADMIN_PASSWORD and ARIADNE_WEBHOOK_SECRET as described above. Use hybrid intake, local CPU images and unused loopback ports. These checks enable writes to the simulator. Use only disposable installations with new project names and empty volumes. Keep Python assertions enabled.

~~~bash
set -e
export ARIADNE_WORKSPACE_IMAGE=ariadne:local
export ARIADNE_FIXTURE_IMAGE=ariadne-jira-fixture:local
export COMPOSE_PROJECT_NAME='ariadne-load01'
export COMPOSE_FILE='compose.yaml:deploy/restore.yaml:deploy/load.yaml'
export ARIADNE_RESTORE_PORT='18890'
export ARIADNE_TEST_PORT="$ARIADNE_RESTORE_PORT"
docker compose up -d --build --wait
python3 -B deploy/check_load.py --count 100 --interval 0.25 --timeout 80 --output .local/load100.json
python3 -B deploy/check_load.py --count 200 --reuse --interval 0.25 --timeout 100 --output .local/load200.json
docker compose down
~~~

The second run retains the first batch. See [measurements](../docs/LOAD.md). For crash testing use a separate installation. The script installs temporary database triggers, kills the workspace twice and advances one lease expiry.

~~~bash
set -e
export ARIADNE_WORKSPACE_IMAGE=ariadne:local
export ARIADNE_FIXTURE_IMAGE=ariadne-jira-fixture:local
export COMPOSE_PROJECT_NAME='ariadne-recovery01'
export COMPOSE_FILE='compose.yaml:deploy/restore.yaml'
export ARIADNE_RESTORE_PORT='18891'
export ARIADNE_TEST_PORT="$ARIADNE_RESTORE_PORT"
docker compose up -d --build --wait
python3 -B deploy/check_recovery.py
~~~

Follow [backup and restore](BACKUP.md) using this recovery project as the source. Keep both installations running. Set ARIADNE_TEST_PORT to the source port and ARIADNE_RESTORE_PORT to the destination port. Run `python3 -B deploy/check_restore.py` with the original admin password. Stop the disposable stacks after comparison. Keep the unencrypted archive private.

## Activation rehearsal

Use a fresh disposable CPU project with webhook delivery and a loopback port above 10000. Set ARIADNE_TEST_PORT and ARIADNE_ADMIN_PASSWORD for that installation. Run these checks in order before other tests on STD. They create synthetic issues, an ML account, model versions and a schedule run. The browser test requires Chrome and installed frontend dependencies.

~~~sh
python3 -B deploy/check_activation.py
node frontend/tests/activation.mjs
~~~

## Local E5 review

The optional [E5 override](e5.yaml) provides a dedicated Python runtime for semantic review. Prepare the two verified [E5 artifacts](../ml/README.md) at .local/e5/model.onnx and .local/e5/tokenizer.json before startup. The workspace runs the encoder as a local process. Weights are mounted read-only and excluded from the build. No inference port is published. The first build needs the base images and Python wheels or an existing build cache. Keep the existing simulator secrets and project name.

For the Linux launcher add `--e5` to the existing invocation, preserving any other enabled options. For example, to start the CPU demo with semantic review, run

```bash
bash deploy/compose.sh --demo --e5 --build
```

For a direct source build, set the [local image variables](#prepare-images) and credentials first, then run

```sh
docker compose -p ariadne -f compose.yaml -f deploy/e5.yaml --profile demo up -d --wait --build
```

For offline restarts use the prepared images with --no-build --pull never. The image ariadne:local-e5 uses ARIADNE_REVIEW_PYTHON for the label scanner only. It does not enable E5 classification. When removing the override, disable pre-training E5 scans first for every project that opted in. Schema 14 upgrades in place and requires a compatible build. Back up before upgrading. [Review instructions](../docs/GUIDE.md#large-label-scans).
