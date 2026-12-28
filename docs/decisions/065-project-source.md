# 065. Pin a Jira connection when creating a project

Catalog discovery, history, training and subsequent issue reads need a consistent source. Store the connection ID in the project profile. Omission retains the built-in simulator for old profiles. A connection revision guards setup requests. Later reads resolve the current credential so administrators can rotate accounts without changing profiles.

A project cannot change sites in place. Block removal and endpoint or deployment type changes for referenced connections. Moving the data without reconciling issue IDs, access, feedback, models and index entries could mix records. The project key remains unique across the installation. Revisit namespacing when two sites need the same project key. Keep simulator-specific routing and visibility checks isolated until real Jira permission semantics are tested.

Use one validated profile for the form and YAML. Connection YAML carries public settings only. Separate documents cover project routing and individual schedules. Credentials, accounts, API tokens, global switches and operational actions remain outside these documents. A single import that applies all of them would combine unrelated privileges and side effects.
