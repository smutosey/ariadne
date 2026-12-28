# Try OpenID Connect with Keycloak

Use the [local workspace](http://127.0.0.1:8787/workspace). Select **Continue with Keycloak** and enter a test account. The separate username and password fields on Ariadne's page accept local accounts only. Keep the local admin for troubleshooting.

This optional Compose setup uses the bundled simulator. It is designed for one trusted host with loopback HTTP. It does not configure corporate SSO or a shared HTTPS deployment. Use the exact workspace URL above so the login cookie and callback have the same host.

## Manual checks

| Account | STD | LAB | What to check |
| --- | --- | --- | --- |
| `observer` | Viewer | No access | Open Models and Analytics. Check issue is absent. |
| `dispatcher` | Operator | Viewer | Check STD-101, then switch to LAB. The check form disappears. |
| `trainer` | No access | ML engineer | Inspect Models and Automation. Project mapping stays unavailable. |
| `lead` | Project administrator | No access | Inspect Profile and YAML. System account management stays unavailable. |
| `unassigned` | No access | No access | Keycloak accepts the password, then Ariadne refuses the session. |

Read the generated passwords locally from `.local/keycloak/users.txt` as the owner of the installation. Keep this file and the import JSON private. Do not copy their contents into tickets or logs.

**Switching accounts.** Sign out of Ariadne. If Keycloak shows the previous name, use the restart icon next to it to return to the username field. A separate private browser window also works. Signing out ends the Ariadne session. The provider keeps its own session and Ariadne requests a fresh login on each attempt.

## First installation

Start with the [local credentials](../deploy/README.md#local-credentials). With Python 3 and Docker Compose available, run from the project root on Linux.

~~~bash
python3 -B deploy/keycloak_setup.py
bash deploy/compose.sh --build --demo --keycloak
~~~

For an existing stack, preserve the original flags. For example, with all [local GPU artifacts](../deploy/README.md#full-local-stack) already prepared, use the following command after the one-time setup.

~~~bash
bash deploy/compose.sh --build --demo --isolated --e5 --cuda --lora --keycloak
~~~

Omit `--build` on offline restarts. Keep `--keycloak` and all other selected options. The launcher can stop the stack with `bash deploy/compose.sh --stop`. The identity provider has a dedicated PostgreSQL volume. Its database, credentials and realm are outside the [Ariadne backup](../deploy/BACKUP.md). The realm is imported only on first initialization. Editing the JSON will not update existing users. Do not regenerate credentials for an existing volume.

The [browser test](../frontend/tests/oidc.mjs) needs Chrome and the [frontend dependencies](../CONTRIBUTING.md#web-interface). Run it as a user with read access to the private test accounts.

~~~bash
node frontend/tests/oidc.mjs < .local/keycloak/users.txt
~~~

## Session and role boundaries

The issuer is `http://localhost:8180/realms/ariadne`. The public client `ariadne` uses authorization code flow and PKCE S256. Only `http://127.0.0.1:8787/api/oidc/callback` is registered. Discovery, dynamic provider selection and external bearer tokens are outside this pilot. The backend exchanges the code on the internal network and validates the signed ID token before creating an Ariadne cookie.

The realm adds an `ariadne_groups` claim to the ID token. Each assignment is a group named `ariadne:PROJECT:role`, such as `ariadne:STD:operator`. Use a single role per project. Unknown projects, conflicting assignments, unsupported roles and empty access fail closed. No mapping grants system admin. Account identity uses the provider subject in a separate namespace. The displayed username does not determine permissions.

Permissions are a snapshot at login. Sessions expire with the ID token or after 15 minutes, whichever comes first. There is no background refresh or immediate provider revocation. Sign out and sign back in to pick up changes. Restarting the workspace invalidates all browser sessions.
