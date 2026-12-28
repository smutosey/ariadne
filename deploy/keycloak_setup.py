"""One-time setup for the optional local Keycloak realm. Never print credentials."""
import json
import os
from pathlib import Path
import secrets

ROOT = Path(__file__).resolve().parents[1]
USERS = {
    "observer": ["STD:viewer"],
    "dispatcher": ["STD:operator", "LAB:viewer"],
    "trainer": ["LAB:ml_engineer"],
    "lead": ["STD:project_admin"],
    "unassigned": [],
}


def realm(passwords):
    return {
        "realm": "ariadne", "enabled": True, "sslRequired": "none",
        "registrationAllowed": False, "resetPasswordAllowed": False,
        "bruteForceProtected": True, "accessTokenLifespan": 900,
        "clients": [{
            "clientId": "ariadne", "enabled": True, "publicClient": True,
            "protocol": "openid-connect", "standardFlowEnabled": True,
            "implicitFlowEnabled": False, "directAccessGrantsEnabled": False,
            "redirectUris": ["http://127.0.0.1:8787/api/oidc/callback"],
            "attributes": {"pkce.code.challenge.method": "S256"},
            "protocolMappers": [{
                "name": "project assignments", "protocol": "openid-connect",
                "protocolMapper": "oidc-group-membership-mapper",
                "config": {"full.path": "false", "claim.name": "ariadne_groups",
                           "id.token.claim": "true", "access.token.claim": "false"}
            }]
        }],
        "groups": [{"name": "ariadne:" + role}
                   for role in sorted({r for roles in USERS.values() for r in roles})],
        "users": [{"username": name, "enabled": True,
                   "firstName": name.title(), "lastName": "Pilot",
                   "email": name + "@example.invalid", "emailVerified": True,
                   "groups": ["/ariadne:" + role for role in roles],
                   "credentials": [{"type": "password", "temporary": False,
                                    "value": passwords[name]}]}
                  for name, roles in USERS.items()]
    }


if __name__ == "__main__":
    os.umask(0o077)
    output = ROOT / ".local/keycloak"
    if output.exists():
        raise SystemExit("Keycloak files already exist. Reuse them with the existing database.")
    output.mkdir(parents=True, mode=0o700)
    passwords = {name: secrets.token_urlsafe(18) for name in USERS}
    (output / "users.txt").write_text("".join(f"{k}  {v}\n" for k, v in passwords.items()))
    (output / "database").write_text(secrets.token_hex(32) + "\n")
    config = output / "ariadne-realm.json"
    config.write_text(json.dumps(realm(passwords)))
    # Only this file is mounted into the non-root container. Parent stays owner-only.
    config.chmod(0o444)
    print("Private test accounts saved to .local/keycloak/users.txt")
