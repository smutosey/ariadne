# Duty desk

The duty desk is for projects using the built-in Jira simulator. Real connections keep their existing issue preview. Only synthetic tickets belong in this exercise.

## Take a shift

1. Sign in as an operator. The desk opens automatically on a simulator project. Check the project picker. Administrators can open **Duty desk** with Ctrl+K or Cmd+K.
2. Select an incoming issue by key or summary. From **Processing**, expand a row and choose **Open in duty desk**. A completed import only indicates that Ariadne processed the issue.
3. Read the description, reporter, suggested route and reason. A rule can suggest a route without a confidence score. Expand similar issues to inspect the available examples.
4. Choose the suggested route or select another configured route. When no route is suggested, select one yourself or defer the issue. **Preview route** lists the exact values before any write.
5. Check the key and every field. **Cancel** returns to the selection. **Confirm route** submits one simulator transition without posting a comment. Wait for the receipt listing the route, version and updated fields. Continue with **Next issue**.
6. Filter by **Dispatched** to see completed handoffs. A receipt distinguishes manual and automatic routing. If the operation is uncertain, refresh the queue and have an administrator check the simulator and audit history before proceeding.

**Skip** changes the current selection. **Defer** moves an issue to a shared queue across shifts. Filter by **Deferred** and choose **Return to queue** to resume. **Suggest a correction** opens a separate review workflow for training feedback. Selecting another destination for dispatch does not by itself approve a training label.

## When the confirmation button is locked

Read the restrictions just above **Confirm route**. A project may require both manual dispatch permission and global writes. Shadow mode is managed in **Processing**. Operators can use **Check again** after an administrator updates the policy.

Administrators can open **Open routing settings** directly in the preview. Save the settings and return to the issue. Ariadne checks the source version, profile and permissions again while keeping the route selected. Review the fields before confirming. Closing settings never submits the issue.

## Prepare a local exercise

1. As a system administrator, select the simulator project. In **Routing**, leave **Enable project routing** off to keep automatic routing disabled. Select **Allow manual dispatch**, choose all routing fields and save. Verify that shadow mode is off.
2. Check the policies of every simulator project before enabling global writes. This switch is shared. Enable it only in an isolated exercise. Stop all writes when finished.
3. In **Jira simulator**, create a new issue. On the bundled LAB profile use the label `vpn` and a synthetic VPN request. Wait for processing, then refresh the operator queue. The rule suggests `remote` with `access` and `tunnel`. After confirmation verify both values and the dispatched status in the simulator.
4. The built-in examples are immutable. Already edited, assigned, shadow-processed or unresolved write attempts are protected from manual dispatch. For stale profile settings reload the workspace and review again.

A fresh queue may have no open issues. Refresh after creating an issue or changing the policy. For API details see the [operator endpoints](API.md#operator-desk). The [browser test](../frontend/tests/desk.mjs) needs a fresh disposable CPU Compose stack and refuses the usual workspace and lab ports.
