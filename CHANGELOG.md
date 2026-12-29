# Changelog

## Unreleased

## [0.2.0](https://github.com/smutosey/ariadne/releases/tag/v0.2.0) · 2026-12-29

### Added

- **Hybrid classification.** Word TF-IDF handles confident predictions. Below the configured threshold (80% initially), or when Word cannot select a route, local Qwen reviews the issue. Compare accuracy, coverage and Qwen calls before activation. Each prediction identifies the stage that handled it.
- **Model setup.** Review history, train candidates, compare results, activate a model and test a sample issue in one guided flow. Scheduled training reuses the active hybrid settings. Rollback restores the threshold with its model.
- **Route descriptions.** Give each class a display name, description, keywords and exclusions in Profile or YAML. Operators see the name alongside the stable ID. Qwen uses the hints without adding them to Jira fields. Search for routes that still need descriptions.
- **Guided configuration.** Follow numbered steps for Jira connections, project creation, profiles, label review, schedules, routing and access. Open in-page instructions for routine operator tasks.

### Changed

- Hybrid suggestions from Qwen require human confirmation in every simulator write mode. If Qwen is unavailable or the issue exceeds its context, the hybrid sends the issue for review.
- Compose and Helm now select the 0.2.0 images. The CPU demo still works without model downloads. Qwen, E5 and LoRA artifacts are optional and supplied separately.

### Fixed

- Removed duplicate instruction numbers, aligned checkboxes and headings, and kept scrollbars clear of routing results and label queues.
- Aligned audit columns, improved readability of resource metrics on narrow screens and restored the top of the page when switching sections.

### Upgrade from 0.1.0

- Back up the deployment and keep the existing credentials and volumes. Existing profiles work without the optional `route_metadata` section. Hybrid classification is opt-in. Train and activate a candidate to enable it.
- Before editing a profile, export its YAML and record the routing policy. Saving clears active, pending and rollback model selections and resets that policy. Retrain and verify routing before enabling writes. LoRA adapters must match the new catalog.
- Live Jira compatibility and Kubernetes deployment remain unverified. Automatic routing and operator dispatch are limited to the simulator.

[Full comparison](https://github.com/smutosey/ariadne/compare/v0.1.0...v0.2.0) · [Model setup](docs/MODELS.md) · [Deployment](deploy/README.md)

## [0.1.0](https://github.com/smutosey/ariadne/releases/tag/v0.1.0) · 2026-12-29

### Added

- Pull prebuilt images with `--pull` and restart offline with `--registry`. See [registry setup](deploy/README.md#registry-images) and [model preparation](docs/MODELS.md).

- Apache-2.0 licensing for Ariadne source, including Rust and frontend package metadata.
- A [Helm chart](charts/ariadne/README.md) for private Kubernetes installations.
- Run Rust, Python, UI and documentation checks on pull requests and pushes to main. Run CI manually for packaging, Jira simulation and backup recovery. Release builds verify Compose and Helm versions and test installation from GHCR.

- Choose System, Light or Dark next to the language switcher. Ariadne remembers the choice per browser origin and follows system changes in System mode.

- Open the [duty desk](docs/DUTY-DESK.md) for a simulator project. Search incoming issues, defer work across shifts, preview route changes and confirm dispatch with a verified receipt.
- Manual dispatch requires separate project opt-in. The global write stop and shadow mode also apply. Database migration 15 adds shared deferral state.

### Changed

- Use matching release tags for Compose and Helm images. Check both rendered deployments against the release workflow and Rust package version in CI.

- Use rose actions, plum navigation and warm surfaces across sign-in, the workspace and the lab. Keep error, review and confirmation colors separate.

- Show all dispatch restrictions beside the locked confirmation button. Administrators can edit routing settings and return to the same issue and route.

- Search available workspace sections with Ctrl+K or Cmd+K. Use the arrow keys and Enter to navigate or Escape to cancel.
- Inspect configured routes before checking an issue, filter processing by status counts and expand individual audit events.
- Group Jira credentials, project mappings, training controls and access settings by task. Review model results and analytics with keyboard-accessible controls.

### Local pilot

- Route synthetic requests with project rules or a local model. Inspect suggested fields and related issues, then confirm or correct the result.
- Configure projects in the browser, export YAML and preview how profile changes affect earlier decisions.
- Compare CPU models, review training labels and roll back an activation. Local Qwen and E5 require separately prepared artifacts.
- Exercise webhook delivery, polling recovery, scheduled work and role-based access in Docker Compose.
- Rehearse two Jira REST metadata formats with [local contract checks](docs/JIRA-CONTRACT.md).

### Fixed

- Workspace titles and descriptions now use the light workspace background. The lab keeps its dark header.

### Limits

The workspace uses the bundled simulator. Compatibility with a live Jira installation remains unverified. See the [release checklist](docs/RELEASE.md#before-publication).
