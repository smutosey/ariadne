# Local Jira contract check

Run from the source root with Rust and Python 3. The [test driver](../deploy/check_jira_contract.py) starts a temporary HTTP server on loopback, runs the CLI against both metadata formats and shuts the server down. No Compose installation or Jira account is needed.

```sh
cargo build --locked --bin ariadne
python3 -B deploy/check_jira_contract.py
```

The [profiles](../examples/jira/check.yaml) use components for META incidents and a single custom option for CATS requests. Both metadata paths must return identical reports. Each profile maps 16 historical issues, indexes 8 approved issues and suggests a route with 1 to 3 related issues. Expected routes are connectivity and finance respectively. The descriptions vary independently of the class. These small synthetic examples test wiring only.

For a separate synthetic server, set ARIADNE_JIRA_URL to an HTTP URL on 127.0.0.1 with an explicit non-default port and optional context path. Unset ARIADNE_JIRA_TOKEN. Run `ariadne jira-check legacy examples/jira/check.yaml` or replace legacy with split. The command disables proxies and redirects. It reads via REST v2, trains in memory and prints a JSON report only after all profiles succeed.

- Check BROWSE_PROJECTS, then request expanded create metadata (legacy) or page through issue types and fields (split). See [Atlassian REST examples](https://developer.atlassian.com/server/jira/platform/jira-rest-api-examples/).
- Validate configured field and option IDs. Multiple fields require explicit combinations. Cascading options are unsupported. Create metadata cannot establish edit permission or transition availability.
- Restrict history by project, type and the supported training and retrieval filters. Check returned rows and pagination. Read an incoming issue again by key before predicting.
- The driver expects failure for a page gap, disabled option, denied permission, forbidden response, redirect, unknown field, missing issue, changed issue identity, foreign project, filter mismatch, duplicate or changing total.

## Workspace boundaries

This diagnostic does not replace the workspace simulator or persist its models. The [webhook API](API.md) accepts a subset of [Jira events](https://developer.atlassian.com/server/jira/platform/webhooks/) with the pilot's own secret header. It discards supplied issue content. Native delivery and authentication on a particular Jira version still require verification.

Run [event checks](../deploy/check_webhooks.py) and [routing checks](../deploy/check_routing.py) only on separate disposable simulator installations. Write receipts check operation, issue, version, field names and requested actions. A receipt alone cannot confirm stored field values. An ambiguous outcome needs review. No live write path is enabled by this check.
