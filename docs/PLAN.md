# Project plan

Ariadne is a preview for evaluating routing with synthetic issues. Start with the [simulator](GUIDE.md#simulate-a-jira-issue). Current behavior is documented in the [guide](GUIDE.md) and [decision log](decisions/README.md).

## 0.2.0

Verify guided setup, profile form and YAML round trips with project permissions. Confirm that route descriptions change the Qwen prompt without changing training issues or Jira outputs. Evaluate accuracy separately on held-out data.

Verify the [model setup flow](MODELS.md) from training through activation and rollback. Validate the [hybrid gate](decisions/068-hybrid.md) with the simulator, including unavailable Qwen and scheduled retraining. Before tagging, reconcile the changelog against the previous release. Verify anonymous image installation and the Helm checksum before publishing the release.

## Source release

- Validate the source inventory, dependency declarations and links in a clean checkout. Run the [release rehearsal](RELEASE.md) before distribution.
- Verify the [chart](../charts/ariadne/README.md) in a disposable namespace. Check the first sign-in, storage after a restart and isolation of the simulator.
- Confirm a private reporting channel and supported versions before opening access.

## Integration milestones

- Verify site-specific permissions, field options, visibility and pagination against an authorized Jira test instance before claiming compatibility. Use the [local contract](JIRA-CONTRACT.md) while access is unavailable.
- Measure route quality and review volume on representative held-out data before selecting thresholds. Evaluate rare and unseen routes separately.
- Require explicit operator authorization, revision checks and recovery from uncertain writes before expanding dispatch beyond the simulator.
