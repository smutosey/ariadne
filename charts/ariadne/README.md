# Ariadne on Kubernetes

This Helm 3 chart runs one workspace with a Jira simulator for internal evaluation. It follows the [Compose workspace](../../compose.yaml) and uses an external PostgreSQL database. The workspace serves the UI and API on port 8787. The simulator listens only on pod loopback. A pod host alias resolves its fixed webhook destination to the workspace in the same pod. Hybrid intake also polls for missed events.

## Prepare the environment

1. Choose a dedicated namespace with restricted access, a network policy enforcing CNI and a StorageClass that supports ReadWriteOnce and group ownership for GID 10001. The default class provisions 5 GiB for models and 1 GiB for simulator state. Set `storage.className`, `storage.models` and `storage.simulator` before installation.
2. Provision a dedicated PostgreSQL 18 database and an application role that can create and own the `ariadne` schema. The [database client](../../backend/src/workstore.rs) uses plaintext PostgreSQL. Provide an encrypted network or a trusted transport proxy. Restrict outbound access to necessary destinations with your cluster policy.
3. Build both [Dockerfile](../../Dockerfile) targets from the same revision at the repository root.

```sh
docker build --target workspace -t ariadne:local .
docker build --target fixture -t ariadne-jira-fixture:local .
```

Load both images on every eligible node. For registry deployments set `images.workspace` and `images.fixture` to complete immutable image references in a values file. Supply any registry credentials through `imagePullSecrets` as a list of objects with a `name` field. The default pull policy is `IfNotPresent`.

### Prebuilt images

After the 0.1.0 images become available, Linux amd64 nodes can use this override file with `helm upgrade --install` and `-f registry-values.yaml`. For an air-gapped cluster, mirror these images first and replace the references with the internal paths and digests. This chart runs the CPU baseline.

```yaml
images:
  workspace: ghcr.io/smutosey/ariadne:0.1.0
  fixture: ghcr.io/smutosey/ariadne-jira-fixture:0.1.0
```

## Supply credentials

Create a Secret named `ariadne-runtime` in the release namespace through your secret manager. Override only its name via `existingSecret`. Keep credentials out of values, shell arguments and source control. Restrict access to Secrets and pod creation, and enable encryption at rest for the cluster.

| Required Secret key | Value |
| --- | --- |
| `ARIADNE_DATABASE_URL` | PostgreSQL URI for the dedicated database with percent-encoded credentials |
| `ARIADNE_ADMIN_PASSWORD` | Unique random password of at least 16 characters for local account `admin` |
| `ARIADNE_JIRA_KEY` | Persistent 32-byte random key encoded as 64 hex digits for stored Jira credentials |
| `ARIADNE_WEBHOOK_SECRET` | Separate random token shared with the simulator, for example 32 bytes encoded as hex |

Only the webhook token reaches the simulator. Keep the Jira encryption key backed up separately from the database. Replacing the key without migrating encrypted credentials makes existing entries unreadable.

## Install and verify

Run from the repository root with the namespace and Secret already in place. The first two commands work offline.

```sh
helm lint --strict charts/ariadne
helm template pilot charts/ariadne --namespace ariadne
helm upgrade --install pilot charts/ariadne --namespace ariadne --wait --timeout 5m
kubectl -n ariadne port-forward --address 127.0.0.1 statefulset/ariadne-pilot 8787:8787
```

In a second terminal run `curl --fail http://127.0.0.1:8787/health`. Expect HTTP 200. Open [the workspace](http://127.0.0.1:8787/workspace) and sign in as **admin**. Use synthetic data for evaluation. External writes stay disabled. See the [connection guide](../../docs/CONNECTIONS.md) for read access and limitations.

The headless Service is internal. With network policy enforcement, this chart permits inbound HTTP only from pods labelled `ariadne-client=true` in the same namespace. Other policies may add access. Keep the default `networkPolicy.enabled` unless equivalent restrictions are in place. For shared access use a trusted TLS proxy. No Ingress or public endpoint is created.

## Operate

Keep one replica. The scheduler and local model files assume one workspace process. Set `resources.workspace` and `resources.fixture` for the expected load. After changing Secret values, restart the pod with `kubectl -n ariadne rollout restart statefulset/ariadne-pilot`. Updating the Secret alone does not refresh environment variables.

Back up the database, both volumes and the encryption key before upgrades. StatefulSet claim templates cannot be resized through a regular chart upgrade. Removing the release leaves the claims, database and external Secret in place. Restore matching state when reusing a release name.
