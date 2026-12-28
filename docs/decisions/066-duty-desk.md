# 066. Separate operator dispatch from automatic routing

Operators need to send one reviewed issue while automatic routing remains disabled. Reusing the automatic switch would allow unrelated imports to change. Treating a training correction as a dispatch would conflate label review with permission to edit an issue.

A project administrator with system access opts into manual routing for the simulator. The shared write switch and shadow mode take precedence. Require a browser session with operator or system administrator rights for that project. Derive fields from the saved profile, compare revisions and require a fresh, unassigned simulator issue. Check the source receipt and applied values before reporting success. Store deferral on the existing import to preserve shift handover. Keep text and reporter out of the audit.

Revisit this design before supporting external Jira writes, editable issue versions, per-route delegations or multiple workspace replicas. A remote connector needs explicit transition and permissions discovery, concurrency protection and recovery from uncertain writes.
