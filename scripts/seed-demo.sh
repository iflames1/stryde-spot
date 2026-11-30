#!/usr/bin/env bash
#
# A small, realistic dataset for development and the demo recording.
#
# The integration suites write thousands of rows into the same database, which
# makes the product impossible to look at honestly. This replaces them with two
# organizations and a handful of Strydes in different states.
#
# It is destructive on purpose and refuses to run anywhere else: `reset` truncates
# the application tables after taking a dump into /tmp.
#
# Usage:
#   scripts/seed-demo.sh            # seed (keeps existing rows)
#   scripts/seed-demo.sh reset      # truncate first, after backing up

set -euo pipefail

API="${API_URL:-http://localhost:8080}"
OUT="${PSQL_ARGS:-}"

if [[ -z "${DATABASE_URL:-}" ]]; then
    echo "DATABASE_URL is not set. Export it from .env first:" >&2
    echo "  set -a; . ./.env; set +a" >&2
    exit 1
fi

psql_run() {
    # shellcheck disable=SC2086
    psql "$DATABASE_URL" $OUT -v ON_ERROR_STOP=1 -q "$@"
}

TUSD8='0x456569838f1d43009a91eba4263147afd7233483'
CONTRACT="${ESCROW_CONTRACT_ADDRESS:-0x00000000000000000000000000000000000000e5}"

if [[ "${1:-}" == "reset" ]]; then
    if [[ "$DATABASE_URL" != *localhost* && "$DATABASE_URL" != *127.0.0.1* ]]; then
        echo "Refusing to reset a non-local database: $DATABASE_URL" >&2
        exit 1
    fi

    backup="/tmp/strydespot-$(date +%Y%m%d-%H%M%S).dump"
    pg_dump "$DATABASE_URL" --format=custom --file="$backup"
    echo "backed up to $backup"

    psql_run <<'SQL'
TRUNCATE TABLE
    escrow_slots, escrow_transactions, escrow_tasks,
    submission_evidence, reviews, verification_runs, submissions,
    stryde_requirements, stryde_activities, strydes, projects,
    organization_members, organizations, wallets, auth_identities,
    provider_connections, sessions, verification_tokens, audit_records,
    domain_events, background_jobs, users
RESTART IDENTITY CASCADE;
SQL
    echo "truncated"
fi

json() { jq -r "$1"; }

register() {
    local email="$1" name="$2"
    # 409 when the account already exists, which is the normal case on a re-run.
    curl -s -o /dev/null -X POST "$API/api/v1/auth/register" \
        -H 'content-type: application/json' \
        -d "{\"email\":\"$email\",\"password\":\"Str0ngPassw0rd!\",\"display_name\":\"$name\"}"

    # Development only: the log email sender has nowhere to deliver a link to,
    # so the address is confirmed directly.
    psql_run -c "UPDATE users SET email_verified_at = now() WHERE primary_email = '$email';"
}

login() {
    local token attempt
    for attempt in 1 2 3 4 5 6; do
        token=$(curl -s -X POST "$API/api/v1/auth/login" \
            -H 'content-type: application/json' \
            -d "{\"email\":\"$1\",\"password\":\"Str0ngPassw0rd!\"}" | json .access_token 2>/dev/null)

        if [[ -n "$token" && "$token" != "null" ]]; then
            echo "$token"
            return
        fi

        # A local run may have signed in a few times already. Waiting is
        # cheaper than asking somebody to restart the API without limits.
        echo "sign-in for $1 was refused; retrying in 20s" >&2
        sleep 20
    done

    echo "could not sign in as $1 after 6 attempts." >&2
    echo "Sign-in is rate-limited (10 per 15 minutes). Running the API with" >&2
    echo "RATE_LIMIT_ENABLED=false makes seeding repeatable." >&2
    exit 1
}

organization() {
    local token="$1" name="$2" slug="$3" description="$4"
    curl -sf -X POST "$API/api/v1/organizations" \
        -H "authorization: Bearer $token" \
        -H 'content-type: application/json' \
        -d "{\"name\":\"$name\",\"slug\":\"$slug\",\"description\":\"$description\"}" \
        | json .slug
}

project() {
    local token="$1" org="$2" name="$3" slug="$4" summary="$5"
    curl -sf -X POST "$API/api/v1/organizations/$org/projects" \
        -H "authorization: Bearer $token" \
        -H 'content-type: application/json' \
        -d "{\"name\":\"$name\",\"slug\":\"$slug\",\"summary\":\"$summary\"}" \
        >/dev/null
}

echo "registering demo accounts"
register "owner@strydespot.local" "Ada Okafor"
register "dev@strydespot.local" "Miles Adeyemi"

OWNER=$(login "owner@strydespot.local")

echo "creating organizations and projects"
NORTHWIND=$(organization "$OWNER" "Northwind Studio" "northwind" "Product design and front-end work for climate-tech teams.")
AEVUM=$(organization "$OWNER" "Aevum Labs" "aevum-labs" "Infrastructure and documentation for the Aevum network.")

project "$OWNER" "$NORTHWIND" "Website" "website" "The public site, pricing and onboarding."
project "$OWNER" "$NORTHWIND" "Design System" "design-system" "Shared components, tokens and accessibility."
project "$OWNER" "$AEVUM" "Protocol" "protocol" "The settlement contract and its tooling."
project "$OWNER" "$AEVUM" "Docs" "docs" "Guides, references and release notes."


# Strydes are seeded as funded-ready drafts. A reward is locked before work is
# offered, so a seeded Stryde that was not funded could not honestly appear on
# the discovery board. Open one in the UI and fund it to demo the real flow.
echo "seeding Strydes"

# One explicit insert per demo Stryde, so the copy is readable and each row is
# independent.
seed_stryde() {
    local project_slug="$1" org_slug="$2" title="$3" summary="$4"
    local description="$5" kind="$6" capacity="$7" reward="$8" review="$9"

    psql_run <<SQL
WITH target AS (
    SELECT p.id AS project_id, o.id AS org_id
    FROM projects p JOIN organizations o ON o.id = p.organization_id
    WHERE o.slug = '$org_slug' AND p.slug = '$project_slug'
), owner AS (
    SELECT id FROM users WHERE primary_email = 'owner@strydespot.local'
), created AS (
    INSERT INTO strydes
        (id, path, project_id, created_by, title, summary, description, kind,
         status, visibility, review_mode, capacity, reward_asset, reward_amount,
         reward_chain_id, reward_token_address, requirement_policy)
    SELECT gen_random_uuid(),
           substr(md5(random()::text), 1, 8),
           target.project_id, owner.id, '$title', '$summary', '$description',
           '$kind', 'draft', 'public', '$review', $capacity, 'erc20',
           $reward::numeric, 44005, '$TUSD8', 'all'
    FROM target, owner
    RETURNING id
)
INSERT INTO escrow_tasks
    (id, stryde_id, chain_id, contract_address, token_address, token_decimals,
     task_key, amount_per_slot, slots, operator_may_pay, funder_user_id,
     funder_address, state)
SELECT gen_random_uuid(), created.id, 44005, lower('$CONTRACT'), '$TUSD8', 6,
       '0x' || replace(created.id::text, '-', '') || repeat('0', 32),
       $reward::numeric, $capacity, ('$review' = 'automatic'), owner.id,
       '0x' || repeat('0', 40), 'awaiting_funding'
FROM created, owner;

INSERT INTO stryde_requirements
    (id, stryde_id, provider, method, params, is_required, mode, position)
SELECT gen_random_uuid(), s.id, 'human', 'manual_approval', '{}'::jsonb, true,
       'manual', 0
FROM strydes s
JOIN projects p ON p.id = s.project_id
JOIN organizations o ON o.id = p.organization_id
WHERE o.slug = '$org_slug' AND p.slug = '$project_slug' AND s.title = '$title';
SQL
}

seed_stryde website "$NORTHWIND" \
    "Rebuild the pricing page" \
    "Three plans, one comparison table, and a clearer reason to upgrade." \
    "The current page hides the difference between plans. Rebuild it around a single comparison table and make the upgrade path obvious on mobile." \
    task 1 450000000 manual

seed_stryde design-system "$NORTHWIND" \
    "Fix keyboard navigation in the dialog" \
    "Focus should return to the trigger, and Escape should close every layer." \
    "Tab order escapes the dialog in Safari, and Escape only closes the outer layer. Fix both and add a test that would have caught it." \
    task 1 250000000 manual

seed_stryde design-system "$NORTHWIND" \
    "Write the contribution guide" \
    "How to add a component without breaking the tokens." \
    "A short guide for new contributors: where components live, how tokens are named, and what a review looks for." \
    content 1 120000000 manual

seed_stryde docs "$AEVUM" \
    "Write the v2 release notes" \
    "Turn the changelog into something a user can read in two minutes." \
    "Cover the multi-place escrow flow and the submission checklist." \
    content 1 150000000 manual

seed_stryde protocol "$AEVUM" \
    "Ship a quickstart for the SDK" \
    "Ten minutes from install to a paid task on testnet." \
    "A single page with a working example, checked against the current package. Two places are funded, so two people can deliver." \
    task 2 300000000 automatic

echo
echo "done. Fund a draft from its page to open it. Sign in as:"
echo "  owner@strydespot.local"
echo "  dev@strydespot.local"
echo "Password: Str0ngPassw0rd!"
