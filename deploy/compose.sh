#!/usr/bin/env bash
# Linux launcher. Secrets are inherited or read from a terminal and never persisted here.
set +x
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

fail() { printf '%s\n' "$1" >&2; exit 1; }

build=false pull=false registry=false stop=false isolated=false demo=false qwen=false cuda=false lora=false e5=false keycloak=false
for option in "$@"; do
    case "$option" in
        --build) build=true ;;
        --pull) pull=true ;;
        --registry) registry=true ;;
        --stop) stop=true ;;
        --isolated) isolated=true ;;
        --keycloak) keycloak=true ;;
        --demo) demo=true ;;
        --qwen) qwen=true ;;
        --cuda) qwen=true; cuda=true ;;
        --lora) qwen=true; lora=true ;;
        --e5) e5=true ;;
        --help|-h)
            echo 'bash deploy/compose.sh [--build | --pull | --registry | --stop] [--demo] [--isolated] [--qwen] [--cuda] [--lora] [--e5] [--keycloak]'
            echo '  --pull      Download registry images for the selected services, then start.'
            echo '  --registry  Start with cached registry images only. No build or download.'
            echo '  --stop      Stop all profiles, regardless of the image source.'
            exit 0 ;;
        *) fail 'Unknown option. Use --help.' ;;
    esac
done
if $pull && $registry; then fail 'Choose either --pull or offline --registry.'; fi
if $pull; then registry=true; fi
if $build && $registry; then fail 'Choose either --build or registry images.'; fi
if $stop && { $build || $pull; }; then fail 'Cannot combine --stop with --build or --pull.'; fi

docker version --format '{{.Server.Version}}'
stack=(docker compose --env-file /dev/null -p ariadne -f compose.yaml)
if $isolated || $stop; then stack+=(-f deploy/isolated.yaml); fi
if $qwen || $stop; then stack+=(-f deploy/qwen.yaml); fi
if $keycloak || $stop; then
    stack+=(-f deploy/keycloak.yaml)
    export ARIADNE_KC_DB_PASSWORD=unused-for-stop
fi
if $keycloak && ! $stop; then
    [[ -s .local/keycloak/database && -s .local/keycloak/ariadne-realm.json ]] || fail 'Run python3 deploy/keycloak_setup.py first.'
    ARIADNE_KC_DB_PASSWORD=$(<.local/keycloak/database)
    [[ $ARIADNE_KC_DB_PASSWORD =~ ^[a-f0-9]{64}$ ]] || fail 'Invalid Keycloak database password file.'
fi
if $stop; then
    # Include optional services even if their models and credentials are gone.
    export ARIADNE_ADMIN_PASSWORD=unused-for-stop ARIADNE_DB_PASSWORD=unused-for-stop
    exec "${stack[@]}" --profile demo down
fi

verify() {
    [[ -f $1 ]] || fail "Missing $1. See the model setup guides in ml/."
    printf '%s  %s\n' "$2" "$1" | sha256sum --check --status || fail "Unexpected checksum for $1."
}
if $e5; then
    verify .local/e5/model.onnx ca456c06b3a9505ddfd9131408916dd79290368331e7d76bb621f1cba6bc8665
    verify .local/e5/tokenizer.json 0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39
    stack+=(-f deploy/e5.yaml)
fi
if $qwen; then
    verify .local/qwen.gguf 3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597
fi
if $cuda; then stack+=(-f deploy/qwen-cuda.yaml); fi
if $lora; then
    manifest=.local/lora/adapters.env
    [[ -f $manifest ]] || fail 'Prepare the adapters first. See ml/LORA.md.'
    declare -A hashes=()
    while IFS= read -r line || [[ -n $line ]]; do
        line=${line%$'\r'}
        [[ $line =~ ^(LORA|PROMPT)_(NS|STD|LAB)=([a-f0-9]{64})$ ]] || fail 'Invalid adapter manifest.'
        key=${line%%=*}
        [[ ! -v hashes[$key] ]] || fail 'Duplicate adapter fingerprint.'
        hashes[$key]=${line#*=}
        export "$line"
    done < "$manifest"
    [[ ${#hashes[@]} == 6 ]] || fail 'Incomplete adapter manifest.'
    for project in NS STD LAB; do
        verify ".local/lora/$project.gguf" "${hashes[LORA_$project]}"
    done
    stack+=(-f deploy/lora.yaml)
fi
if $registry; then
    unset ARIADNE_WORKSPACE_IMAGE ARIADNE_FIXTURE_IMAGE ARIADNE_E5_IMAGE
    stack+=(-f deploy/registry.yaml)
else
    # Keep source builds separate from the cached release tags.
    export ARIADNE_WORKSPACE_IMAGE=ariadne:local
    export ARIADNE_FIXTURE_IMAGE=ariadne-jira-fixture:local
    export ARIADNE_E5_IMAGE=ariadne:local-e5
fi
if $demo; then stack+=(--profile demo); fi

secret() {
    if [[ -z ${!1:-} ]]; then
        [[ -t 0 ]] || fail "Set $1 in the environment."
        IFS= read -rs -p "$2: " "$1"
        printf '\n' >&2
    fi
    export "$1"
}
secret ARIADNE_ADMIN_PASSWORD 'Admin password (16+ characters)'
(( ${#ARIADNE_ADMIN_PASSWORD} >= 16 )) || fail 'Use at least 16 characters.'
secret ARIADNE_DB_PASSWORD 'Database password (32+ hex digits, reuse for existing volume)'
[[ $ARIADNE_DB_PASSWORD =~ ^[a-fA-F0-9]{32,}$ ]] || fail 'Expected 32 or more hex digits for the database.'
if [[ ${ARIADNE_INTAKE_MODE:-hybrid} == poll ]]; then
    unset ARIADNE_WEBHOOK_SECRET
else
    secret ARIADNE_WEBHOOK_SECRET 'Webhook secret (32+ hex digits)'
    [[ $ARIADNE_WEBHOOK_SECRET =~ ^[a-fA-F0-9]{32,}$ ]] || fail 'Expected 32 or more hex digits for the webhook.'
    [[ $ARIADNE_WEBHOOK_SECRET != "$ARIADNE_DB_PASSWORD" && $ARIADNE_WEBHOOK_SECRET != "$ARIADNE_ADMIN_PASSWORD" ]] ||
        fail 'Choose a separate webhook secret.'
fi
[[ $ARIADNE_DB_PASSWORD != "$ARIADNE_ADMIN_PASSWORD" ]] || fail 'Choose a separate database password.'
if $build; then
    docker pull postgres:18-bookworm
    if $keycloak; then "${stack[@]}" pull --policy missing keycloak; fi
    if $qwen; then "${stack[@]}" pull --policy always qwen; fi
    "${stack[@]}" build
elif $pull; then
    "${stack[@]}" pull --policy always
fi
"${stack[@]}" up --wait --no-build --pull never -d
echo 'Open http://127.0.0.1:8787/workspace and sign in as admin.'
if $demo; then echo 'Lab http://127.0.0.1:8788/'; fi
