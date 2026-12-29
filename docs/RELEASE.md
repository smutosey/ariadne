# Local release rehearsal

## Try the demo

On Linux with Docker Engine and Compose, run `bash deploy/compose.sh --build --demo` from the repository root. Follow the prompts for local credentials. Downloading base images and dependencies requires connectivity on first build. Use the [Compose CLI guide](../deploy/README.md) for manual setup.

1. Open [the workspace](http://127.0.0.1:8787/workspace) as **admin**. Select STD and open **Jira simulator**.
2. Create a fictional service access issue with label `vpn` and both readers. Leave webhook delivery enabled. In **Check issue**, expect the network route.
3. Replace the label with `payment`. A new check should suggest billing. The first decision remains in **Incoming issues**.
4. To exercise training, [configure OPS](GUIDE.md#add-a-project), train a CPU candidate in **Models**, activate it and inspect OPS-101. Keep routing disabled.
5. Stop with `bash deploy/compose.sh --stop`. The volumes persist.

## Verify the source

Run [the contributor checks](../CONTRIBUTING.md). The [rehearsal](../deploy/check_release.py) compares a sorted source list against tracked and non-ignored untracked paths, checks common private file markers and embedded SQL, and builds using the current working files. The temporary copy excludes Git history. It runs [project setup](../deploy/check_setup.py) and [simulator acceptance](../deploy/check_simulator.py). This is a working-tree test. Repeat in a clean clone of the actual release commit before distribution. Pattern checks cannot establish provenance or rule out every secret.

## Dependency evidence

[Inventory](dependencies.tsv) records package, version and declared licenses from Cargo metadata, both npm lockfiles and [Python package metadata](../ml/package-licenses.tsv) sampled from the installed CPU and Linux training environments. Entries are distinct within each source. Python rows reflect direct pins in the supplied lists. A declaration is not an approval to distribute. Review exact platform binaries separately, especially NumPy bundled libraries and NVIDIA proprietary packages used in optional training. See [UI notices](../frontend/public/THIRD-PARTY-NOTICES.txt). Container layers, external tools and model weights are outside this source inventory.

Model cards declare Apache-2.0 for [Qwen3](https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507) and [Unsloth GGUF](https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF), and MIT for [multilingual E5 small](https://huggingface.co/intfloat/multilingual-e5-small) and [RuBERT tiny](https://huggingface.co/cointegrated/rubert-tiny). No weights or adapters are included. Before any separate distribution, review the exact revision and accompanying terms. See [Qwen](../ml/qwen.md), [training](../ml/LORA.md) and [E5](../ml/README.md) for artifact references.

For Kubernetes, [validate the Helm chart](../charts/ariadne/README.md#install-and-verify) before deploying to a dedicated test namespace.

## Before publication

- Verify ownership of source, examples, reports and documentation. Review the release tree, history, author and committer fields before distribution.
- Verify the [Apache License 2.0](../LICENSE) against package metadata. Review third-party notices separately before distributing images or binaries.
- Confirm the project name and a private [security contact](../SECURITY.md). Review public documentation for internal references.
- Repeat checks in a clean clone, including the [CI workflow](../.github/workflows/ci.yml). It has read-only repository permissions and no publishing step. Require separate authorization to publish.

## Prepare version 0.2.0

After the source review, verify the hosted checks and the [browser rehearsal](#browser-rehearsal). Finalize the dated changelog and confirm authorization to publish the versioned images. Use the same reviewed commit for main and tag `v0.2.0`. Keep release tags immutable.

The [release workflow](../.github/workflows/release.yml) is manual. Select main and enter `v0.2.0` to run the base tests and packaging checks, verify the tag, build three Linux amd64 images and push to GHCR. It then creates a draft GitHub release with a Helm package and its checksum. **Images are pushed before the draft is created.** A fresh runner downloads all three images anonymously, verifies the source revision, tests the CPU demo, checks the E5 runtime and restarts from cached images. Only publish the draft after that job succeeds.

Verify the package access policy and image digests individually. If a push fails, inspect the registry for partial uploads before retrying. Test [registry mode](../deploy/README.md#registry-images) on a fresh machine, check the attached chart checksum and review the draft before publishing. Do not include model files or credentials.

## Browser rehearsal

Install Chrome, Docker Compose, Python and Node.js. From the repository root run `npm ci --prefix frontend --no-audit --no-fund` once, then `python3 -B deploy/check_release.py --journey`.

The runner builds a separate CPU installation from the source list, generates temporary credentials and discovers its loopback port. [Chrome](../frontend/tests/journey.mjs) exercises setup, access, activation, synthetic intake, the operator workflow, mobile sign-in and rejection of an intentionally incorrect proposal. The runner also checks [review policy](../deploy/check_review.py) and [analytics](../deploy/check_analytics.py). It removes this temporary Compose project and its volumes on exit. Keep the existing `--smoke` check for installation without Chrome. See the [manual steps](GUIDE.md#first-line-review-walkthrough).
