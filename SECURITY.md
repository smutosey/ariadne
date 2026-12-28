# Security policy

Ariadne is a local preview for synthetic data. There is no supported production release or maintenance window. Use the bundled Jira simulator and keep the installation on loopback.

## Report privately

**Do not open an issue or pull request for a suspected vulnerability.** Keep details out of discussions, screenshots and public build logs.

If the owner gave you access to this preview, contact them through the same private channel. If you have no established private channel, ask the person who provided access for a private introduction without describing the vulnerability. No dedicated reporting address or GitHub private reporting channel has been confirmed.

In your private report, include only what is needed to reproduce the behavior locally.

- Revision, operating system, deployment mode and affected component.
- Minimum role and project access required.
- Expected behavior, observed result and impact.
- Minimal steps using fictional issues on a disposable simulator.

Omit real issue data, identities, request headers, tokens, dumps, backups and model files. If the behavior cannot be reproduced safely, describe the observation without attempting further tests.

## Local operations

- Keep both [routing switches](docs/GUIDE.md#routing-in-the-simulator) off except during a deliberate simulator test.
- Use a dedicated admin password and [scoped accounts and tokens](docs/GUIDE.md#manage-access). Supply credentials through the environment or the [interactive launcher](docs/GUIDE.md#launch-on-linux).
- Restrict access to Docker, the database, model directories and [unencrypted backups](deploy/BACKUP.md). Keep these artifacts out of support requests.

If a credential is exposed, isolate the installation and disable routing. Revoke the exposed token or rotate the affected credential at its source. Review the audit trail privately and verify access before resuming the pilot.

## Before public access

The owner must establish and test a private reporting channel, update these instructions and identify supported versions in the [release review](docs/RELEASE.md#before-publication).
