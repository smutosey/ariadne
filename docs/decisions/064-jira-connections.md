# 064. Separate Jira connection checks from simulator workflows

The workspace depends on simulator-only visibility, metadata and receipt endpoints. Replacing the global URL would send unrelated jobs to an unverified destination and mix project identities across sites.

Use revisioned settings and authenticated encryption for browser-managed Jira accounts. Storing only deployment aliases forced an operator to update the environment for every new account. The deployment now owns the master key and network policy. Operators can still provide aliases. Manual accounts need a separate explicit write grant for the exact URL. Network isolation remains enabled in the lab.

The database holds ciphertext and a public configuration. AES-256-GCM binds the account to the connection and destination. The UI can replace an account and cannot read one back. Recovering a database requires the corresponding master key. Revisit envelope encryption with a key management service if unattended rotation becomes necessary.

Keep interactive connection checks separate from project jobs. Revisit project binding after connection-scoped project IDs, field discovery, visibility and idempotent write recovery have contract tests. See [operator instructions](../CONNECTIONS.md).
