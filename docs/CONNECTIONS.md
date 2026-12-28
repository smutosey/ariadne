# Jira connections

Sign in with the local installation administrator and open **Connections** in the [workspace](http://127.0.0.1:8787/workspace). Project administrators cannot inspect or change connections.

## Try it on the simulator

1. Choose **New connection**. Enter a name, keep **Data Center** and the **fixture** credential, and select **Dry-run**.
2. Save and select **Test connection**. Change **Jira project** to STD. The simulator grants browsing and editing. It denies comments and transitions.
3. Enter STD-101. Use the following synthetic fields and choose **Preview change**.

```json
{"components":[{"id":"10001"}]}
```

The preview checks the field's set operation. It does not validate the component ID against Jira. You can also try the Cloud project listing with the same simulator. The fixture never accepts real edits through Connections. **Remove** deletes the saved connection and its check result.

Each connection has its own settings, revision and last check. Editing settings clears the result. A test reads project keys and names, then checks permissions for one project. Results are snapshots, not continuous monitoring. A successful check does not guarantee access to every issue. Selecting a project in the check result only scopes the check. Use [New project](#bind-a-project) to bind a source.

## Set up an account in the browser

1. Use the local loopback workspace or a deployment protected by HTTPS. Type a canonical HTTPS Jira base URL, optionally including a context path. Do not include credentials, query parameters or fragments in the URL.
2. Select **Basic / API token** and enter a username or email plus password or API token. For **Bearer / PAT**, enter the token only. Anonymous access is also available. If deployment aliases exist, select **Enter manually** to use a different account.
3. For an internal CA, select **Add a private CA certificate** and paste public PEM certificates only. Never paste a private key. TLS verification remains enabled.
4. Save the connection. For an unfinished authenticated connection, leave all account fields empty to save a draft. Saving does not contact Jira. A check sends the credentials to the saved destination. Only check authorized systems.

Saved credentials cannot be displayed. **Replace credentials** accepts a complete new account and optional CA. **Keep saved credentials** cancels the replacement. Timeout and retry changes retain the account. Changing the destination or authentication method requires fresh credentials. Switching to a deployment alias requires confirmation to remove the encrypted account.

## Provision the encryption key once

Supply ARIADNE_JIRA_KEY to the workspace through the deployment environment. Generate a random 32-byte key encoded as 64 hex digits. For instance, for a new installation use the following command and persist the value in your deployment secret store before starting the workspace.

    export ARIADNE_JIRA_KEY="$(openssl rand -hex 32)"

Reuse the same key on every restart. Keep a separate protected recovery copy outside PostgreSQL and application backups. Without this key, saved accounts cannot be decrypted. Replacing the key requires re-entering the accounts. The simulator still works without a key.

The [vault](../backend/src/jira_vault.rs) encrypts the username, password or token and optional CA together with AES-256-GCM. Each save uses a fresh random nonce. The authentication tag binds the payload to the connection ID, base URL, authentication method and CA setting. Names, URLs, credential aliases, project lists and status reports remain visible to the installation administrator. Restrict access to the host, container environment and database backups.

## Network policy and optional deployment aliases

Manual HTTPS destinations are chosen by installation administrators. Enforce approved destinations at the network boundary. ARIADNE_JIRA_TARGETS is optional and supplies existing deployment aliases. These credentials stay in the environment. Avoid printing the environment or expanded Compose configuration. No per-account environment setup is required for browser-managed accounts.

- The isolated deployment has no external Jira route. An approved test network must provide connectivity separately. Changing ARIADNE_JIRA_URL is unsupported.
- The client uses REST v2 for Server and Data Center and v3 for Cloud. It follows no redirects. Set 1–60 seconds per request and 0–3 read retries for connection failures, timeouts and HTTP 502–504. Checks stop after 90 seconds. Maximum response size is 4 MiB per page and the catalog limit is 5,000 projects.

## Write controls

**Read-only** permits connection and permission checks. **Dry-run** also checks issue edit metadata and previews a payload. **Read & Write** requires a saved write mode and issue key confirmation. For manual accounts the exact base URL must appear in ARIADNE_JIRA_WRITE_URLS (space-separated). For a deployment alias its write flag must be true. It permits a manual PUT for editable components and customfield_N fields only. GET checks precede the request. PUT is never retried. After an ambiguous network error, inspect the issue before any new attempt.

No live Jira instance has been tested. Keep writes disabled until separately authorized. See the [API](API.md), [design decision](decisions/064-jira-connections.md) and [browser test](../frontend/tests/connections.mjs).

## Bind a project

Choose **New project → Jira connection**. The first entry is the built-in simulator. Select a saved connection to load that site's catalog. Drafts are disabled. Pick a project to fetch issue types and candidate fields. Only resolved history for the selected type supplies observed route combinations on external sites. Inspect those combinations before creating the project. Changing the site discards the setup draft after confirmation.

The profile stores the connection ID, never its credentials. The header shows the saved connection name. An administrator can rotate credentials, but cannot delete an in-use connection or change its endpoint or deployment type. The project key must be unique across the installation. If settings change during setup, reload the project list before retrying.

External projects are read-only for project workflows. Creating one allows background reads if polling is enabled. The installation administrator is responsible for granting project access consistent with the Jira account's permissions. Automatic writes, simulator controls, the processing and correction screens and visibility-dependent suggestions are unavailable for external sources. The isolated demo has no network route to an external site. Real Jira versions and custom field shapes remain unverified.

## Transfer configuration

| Location | What the YAML includes | How to apply |
| --- | --- | --- |
| Connections → Connection YAML | URL, name, deployment type, authentication method, mode, timeout and retries | Load from form or import a file, apply to form, verify account details and save |
| New project | Profile and optional connection ID | Select the same source, then use Create from YAML or edit the mapped classes as YAML before creation |
| Profile ↔ YAML | Project fields, class mappings, filters, rules, search options and the fixed source | Switch editors without saving. Save profile commits the draft |
| Routing → YAML | Simulator routing policy for the selected project | Apply to form and save routing. The global switch stays separate |
| Automation → YAML | Cron, time zone and enabled flag for one task | Select the task, apply to form and save the schedule |

Do not paste credentials into YAML. For a transfer to another installation, first configure the account and use the destination connection ID in the new profile. Omit connection to use the built-in simulator. Form changes regenerate YAML and can discard comments. Downloading a saved project exports the persisted revision. User accounts, tokens, audit history, models, immediate actions and installation secrets are not configuration exports.
