# Contributing to Ariadne

Ariadne is a local preview. Use fictional tickets in the bundled simulator for development, tests, screenshots and bug reports. Contributions are covered by the [Apache License 2.0](LICENSE). Only submit material you have the right to contribute.

## Start with a workflow

Try the [CPU demo](README.md#run-the-demo) with a fictional issue. Pick one behavior to change and write down what the operator should see. For example, when two routes conflict, the operator should see a review decision with a reason and the simulator should record no write.

| Area | Start here | What to exercise |
| --- | --- | --- |
| Routing | [Project decisions](backend/src/project.rs) and [sample profiles](examples/contracts/profiles.yaml) | A known route, a conflict and missing context |
| Integration | [Jira adapter](backend/src/jira.rs) and [local contract](docs/JIRA-CONTRACT.md) | Two profiles with different field types and a permission failure |
| Interface | [Svelte components](frontend/src) and [translations](frontend/src/locales) | English and Russian, light and dark themes, keyboard navigation and a narrow screen |
| Model quality | [Training](backend/src/ml.rs) and [evaluation guide](docs/GUIDE.md#model-quality) | Identical feature preparation at training and inference, plus a held-out comparison |

For suspected security problems, follow the [private reporting instructions](SECURITY.md#report-privately). Keep sensitive details out of issues and pull requests.

## Development loop

On Linux, use Git, rustup with the [pinned toolchain](rust-toolchain.toml), Node.js 22, Python 3.12, Helm 3 and Docker Compose with Linux containers. Run commands from the repository root. The first build may download tools, packages and images. The CPU demo needs no model weights.

### Rust and simulator

~~~sh
cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --locked --bin ariadne
python3 -B deploy/check_jira_contract.py
python3 -B -m unittest discover -s examples/jira
~~~

The contract test starts its own loopback fixture. The default Rust test command skips opt-in integration tests. Record skipped checks separately. See [operations](deploy/README.md) for additional drills.

### Web interface

~~~sh
npm ci --prefix frontend --no-audit --no-fund
npm --prefix frontend run check
npm --prefix frontend run build
~~~

With Chrome installed, run the [layout and localization checks](frontend/tests/locales.mjs) against the built UI. They use mocked API responses.

~~~sh
node frontend/tests/locales.mjs
~~~

For an operator workflow change, run the [browser rehearsal](docs/RELEASE.md#browser-rehearsal) on a disposable installation.

~~~sh
python3 -B deploy/check_release.py --journey
~~~

### Native workspace

For local development on Linux, build the UI as above and run `cargo build --release --locked`. The lab runs independently with `ARIADNE_BIND=127.0.0.1:8789 target/release/ariadne serve examples/northstar`. Set `ARIADNE_QWEN=1` and `ARIADNE_FEWSHOT=1` only after starting the [local model server](ml/qwen.md).

For the workspace, start the simulator in a separate terminal with `env -i PATH="$PATH" ARIADNE_MOCK_BIND=127.0.0.1 python3 -I -B examples/jira/mock.py`. Keep that terminal open. Supply `ARIADNE_DATABASE_URL` for an isolated local PostgreSQL database and `ARIADNE_ADMIN_PASSWORD` through the environment in the application terminal. Use a dedicated password of at least 16 characters.

~~~bash
export ARIADNE_JIRA_URL=http://127.0.0.1:8790
export ARIADNE_BIND=127.0.0.1:8788
target/release/ariadne workspace
~~~

Open [the workspace](http://127.0.0.1:8788/workspace) and sign in as admin. Stop both processes with Ctrl+C.

### Documentation and ML checks

Create a virtual environment and install the pinned documentation tools. The checker resolves relative links and headings against the source list and parses JSON, YAML and fenced data examples. It does not contact external sites.

~~~sh
python3 -m venv .local/docs-env
. .local/docs-env/bin/activate
python3 -m pip install -r deploy/check_docs_requirements.txt
python3 -B deploy/check_docs.py
python3 -B -m unittest discover -s deploy
python3 -B -m unittest discover -s ml
~~~

### Helm chart

Use Helm 3, Docker Compose and the Python environment above to verify release references offline. No Kubernetes cluster is required.

~~~sh
helm lint charts/ariadne
helm template ariadne charts/ariadne > /dev/null
python3 -B deploy/check_images.py
~~~

### Source and installation

~~~sh
python3 -B deploy/check_release.py
python3 -B deploy/licenses.py --check
python3 -B deploy/check_release.py --smoke
~~~

Use a local Docker context. The last command fetches the PostgreSQL image if absent, builds from a temporary source copy, starts a separate CPU installation on a random loopback port and removes its containers, volumes and image tags. The [CI workflow](.github/workflows/ci.yml) runs Rust, UI, Python and documentation checks on pull requests and pushes to `main`.

For the full Docker checks, choose **Actions → Ariadne CI → Run workflow**. A manual run adds source and license checks, Helm and Compose validation, the local Jira contract, a disposable demo and backup recovery. The release workflow checks packaging and installs the published images on a fresh runner.

If the source check reports a mismatch, compare the output of `git ls-files -co --exclude-standard` with the [source list](deploy/source-files.txt). Review each difference, including embedded SQL migrations, then keep the list sorted and unique. Never regenerate the list blindly.

## Submit a pull request

- Prefer Rust for backend changes. Keep Jira access, networking and model adapters outside the routing core. Put project, field and option IDs in profiles. Explain any new runtime dependency and how to verify it on an offline CPU host.
- Add a regression test with synthetic data. Keep writes disabled by default. Exercise writes only against the simulator. Keep issue content, reporter identities and tokens out of logs.
- Update the [API contract](docs/openapi.json), both interface languages and affected examples when behavior changes. For model claims, include the baseline, dataset split, metric and reproduction command.
- For dependency changes, regenerate the [inventory](docs/dependencies.tsv) with `python3 -B deploy/licenses.py`. Update [optional Python metadata](ml/package-licenses.tsv) from the exact installed versions. Review notice changes separately.
- Inspect `git status --short`, `git diff` and `git diff --cached`. Read new files separately. Exclude archives, dumps, corporate configurations, certificates, real tickets, credentials, weights, private model outputs and build directories.
- Summarize the observable change, how to reproduce it, the checks run and any remaining limitations. For a UI change, include a screenshot with synthetic data or describe how to reproduce the visible result.
