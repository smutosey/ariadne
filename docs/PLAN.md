# Project plan

Ariadne is a preview for evaluating routing with synthetic issues. Start with the [simulator](GUIDE.md#simulate-a-jira-issue). Current behavior is documented in the [guide](GUIDE.md) and [decision log](decisions/README.md).

## Source release

- Validate the source inventory, dependency declarations and links in a clean checkout. Run the [release rehearsal](RELEASE.md) before distribution.
- Verify the [chart](../charts/ariadne/README.md) in a disposable namespace. Check the first sign-in, storage after a restart and isolation of the simulator.
- Confirm a private reporting channel and supported versions before opening access.

## Integration milestones

- Verify site-specific permissions, field options, visibility and pagination against an authorized Jira test instance before claiming compatibility. Use the [local contract](JIRA-CONTRACT.md) while access is unavailable.
- Measure route quality and review volume on representative held-out data before selecting thresholds. Evaluate rare and unseen routes separately.
- Require explicit operator authorization, revision checks and recovery from uncertain writes before expanding dispatch beyond the simulator.
