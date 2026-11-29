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
    submission_evidence, reviews, verification_runs, submissions,
    escrow_transactions, escrow_tasks, assignments, applications,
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
    local token
    token=$(curl -s -X POST "$API/api/v1/auth/login" \
        -H 'content-type: application/json' \
        -d "{\"email\":\"$1\",\"password\":\"Str0ngPassw0rd!\"}" | json .access_token 2>/dev/null)

    if [[ -z "$token" || "$token" == "null" ]]; then
        echo "could not sign in as $1." >&2
        echo "The API rate-limits sign-in (10 per 15 minutes). With the API run as" >&2
        echo "RATE_LIMIT_ENABLED=false, seeding can be repeated freely." >&2
        exit 1
    fi

    echo "$token"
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

stryde() {
    local token="$1" org="$2" project="$3" body="$4"
    local response id version
    response=$(curl -sf -X POST "$API/api/v1/organizations/$org/projects/$project/strydes" \
        -H "authorization: Bearer $token" \
        -H 'content-type: application/json' \
        -d "$body")
    id=$(echo "$response" | json .id)
    version=$(echo "$response" | json .version)

    curl -sf -X POST "$API/api/v1/strydes/$id/transitions" \
        -H "authorization: Bearer $token" \
        -H 'content-type: application/json' \
        -d "{\"trigger\":\"publish\",\"version\":$version}" >/dev/null

    echo "$id"
}

stryde_draft() {
    local token="$1" org="$2" project="$3"
    curl -sf -X POST "$API/api/v1/organizations/$org/projects/$project/strydes" \
        -H "authorization: Bearer $token" \
        -H 'content-type: application/json' \
        -d '{
          "title":"Refresh the onboarding checklist",
          "summary":"A shorter first-run checklist, with the steps in the order people do them.",
          "kind":"task","application_mode":"open","capacity":1,
          "reward_asset":"erc20","reward_amount":"175000000","reward_chain_id":44005,
          "reward_token_address":"'"$TUSD8"'",
          "requirement_policy":"all","requirements":'"$REVIEW"'
        }' >/dev/null
}

REVIEW='[{"provider":"human","method":"manual_approval","params":{},"mode":"manual"}]'
TUSD8='0x456569838f1d43009a91eba4263147afd7233483'

echo "registering demo accounts"
register "owner@strydespot.local" "Ada Okafor"
register "dev@strydespot.local" "Miles Adeyemi"

OWNER=$(login "owner@strydespot.local")
DEV=$(login "dev@strydespot.local")

echo "creating organizations and projects"
NORTHWIND=$(organization "$OWNER" "Northwind Studio" "northwind" "Product design and front-end work for climate-tech teams.")
AEVUM=$(organization "$OWNER" "Aevum Labs" "aevum-labs" "Infrastructure and documentation for the Aevum network.")

project "$OWNER" "$NORTHWIND" "Website" "website" "The public site, pricing and onboarding."
project "$OWNER" "$NORTHWIND" "Design System" "design-system" "Shared components, tokens and accessibility."
project "$OWNER" "$AEVUM" "Protocol" "protocol" "The settlement contract and its tooling."
project "$OWNER" "$AEVUM" "Docs" "docs" "Guides, references and release notes."

# A rewarded Stryde is published as `pending_funding`: it is the organization's
# to fund, and contributors only see it once the money is in escrow. The unpaid
# ones below are open immediately, which keeps the discovery board honest without
# pretending money was locked.
echo "publishing Strydes"

stryde "$OWNER" "$NORTHWIND" website '{
  "title":"Rebuild the pricing page",
  "summary":"Three plans, one comparison table, and a clearer reason to upgrade.",
  "description":"The current page hides the difference between plans. Rebuild it around a single comparison table, keep the copy we already have where it works, and make the upgrade path obvious on mobile.",
  "kind":"task","application_mode":"open","capacity":1,
  "reward_asset":"erc20","reward_amount":"450000000","reward_chain_id":44005,
  "reward_token_address":"'"$TUSD8"'",
  "deadline_at":"'"$(date -u -d '+12 days' +%Y-%m-%dT%H:%M:%SZ)"'",
  "requirement_policy":"all","requirements":'"$REVIEW"'
}' >/dev/null

stryde "$OWNER" "$NORTHWIND" design-system '{
  "title":"Fix keyboard navigation in the dialog",
  "summary":"Focus should return to the trigger, and Escape should close every layer.",
  "description":"Tab order escapes the dialog in Safari, and Escape only closes the outer layer of nested dialogs. Fix both, add a test that would have caught it.",
  "kind":"task","application_mode":"open","capacity":1,
  "reward_asset":"none",
  "deadline_at":"'"$(date -u -d '+5 days' +%Y-%m-%dT%H:%M:%SZ)"'",
  "requirement_policy":"all","requirements":'"$REVIEW"'
}' >/dev/null

stryde "$OWNER" "$NORTHWIND" design-system '{
  "title":"Write the contribution guide",
  "summary":"How to add a component without breaking the tokens.",
  "description":"A short guide for new contributors: where components live, how tokens are named, and what a review looks for.",
  "kind":"content","application_mode":"open","capacity":1,
  "reward_asset":"erc20","reward_amount":"120000000","reward_chain_id":44005,
  "reward_token_address":"'"$TUSD8"'",
  "requirement_policy":"all","requirements":'"$REVIEW"'
}' >/dev/null

stryde "$OWNER" "$AEVUM" docs '{
  "title":"Write the v2 release notes",
  "summary":"Turn the changelog into something a user can read in two minutes.",
  "description":"Cover the escrow flow, the new review screen and the breaking change to submission payloads.",
  "kind":"content","application_mode":"approval_required","capacity":1,
  "reward_asset":"erc20","reward_amount":"150000000","reward_chain_id":44005,
  "reward_token_address":"'"$TUSD8"'",
  "deadline_at":"'"$(date -u -d '+8 days' +%Y-%m-%dT%H:%M:%SZ)"'",
  "requirement_policy":"all","requirements":'"$REVIEW"'
}' >/dev/null

stryde "$OWNER" "$AEVUM" protocol '{
  "title":"Audit the escrow settlement path",
  "summary":"Find the ways a refund or a double payment could still happen.",
  "description":"Review the contract and the API confirmation path together. We want findings, not fixes: a written report with severity and a reproduction for each.",
  "kind":"research","application_mode":"approval_required","capacity":1,
  "reward_asset":"erc20","reward_amount":"900000000","reward_chain_id":44005,
  "reward_token_address":"'"$TUSD8"'",
  "requirement_policy":"all","requirements":'"$REVIEW"'
}' >/dev/null

stryde "$OWNER" "$AEVUM" protocol '{
  "title":"Ship a quickstart for the SDK",
  "summary":"Ten minutes from install to a funded task on testnet.",
  "description":"A single page with a working example, checked against the current package.",
  "kind":"task","application_mode":"open","capacity":2,
  "reward_asset":"none",
  "requirement_policy":"all","requirements":'"$REVIEW"'
}' >/dev/null

stryde "$OWNER" "$NORTHWIND" website '{
  "title":"Design a print-ready brand sheet",
  "summary":"One page with the mark, type scale and colour tokens.",
  "description":"For partners who ask how to use the brand. Vector, print safe, and matching the product.",
  "kind":"challenge","application_mode":"open","capacity":1,
  "reward_asset":"erc20","reward_amount":"600000000","reward_chain_id":44005,
  "reward_token_address":"'"$TUSD8"'",
  "requirement_policy":"all","requirements":'"$REVIEW"'
}' >/dev/null

echo "claiming one Stryde as the contributor"
# A listing carries the short path; claiming and delivering take the id, so the
# detail is read once and both are taken from it.
OPEN_PATH=$(curl -sf "$API/api/v1/strydes?limit=50&status=open" \
    | jq -r 'first(.data[] | select(.title == "Fix keyboard navigation in the dialog") | .path) // ""')

if [[ -n "$OPEN_PATH" ]]; then
    VIEW=$(curl -sf "$API/api/v1/strydes/$OPEN_PATH")
    OPEN_ID=$(echo "$VIEW" | json .id)
    VERSION=$(echo "$VIEW" | json .version)

    curl -sf -X POST "$API/api/v1/strydes/$OPEN_ID/claim" \
        -H "authorization: Bearer $DEV" \
        -H 'content-type: application/json' \
        -d "{\"version\":$VERSION}" >/dev/null
    curl -sf -X POST "$API/api/v1/strydes/$OPEN_ID/start" \
        -H "authorization: Bearer $DEV" \
        -H 'content-type: application/json' -d '{}' >/dev/null

    curl -sf -X POST "$API/api/v1/strydes/$OPEN_ID/submissions" \
        -H "authorization: Bearer $DEV" \
        -H 'content-type: application/json' \
        -d '{
          "summary":"Focus now returns to the trigger, and Escape closes one layer at a time.",
          "content":"## What changed\n\n- Focus is restored on close\n- `Escape` closes the top layer only\n- Added a Playwright test for both\n\n| Case | Before | After |\n| --- | --- | --- |\n| Safari tab order | escaped | contained |",
          "evidence":[]
        }' >/dev/null
fi

echo "leaving one Stryde as a draft"
stryde_draft "$OWNER" "$NORTHWIND" website

echo
echo "done. Sign in with either account (password: Str0ngPassw0rd!):"
echo "  owner@strydespot.local"
echo "  dev@strydespot.local"
