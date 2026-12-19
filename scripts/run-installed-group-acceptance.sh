#!/usr/bin/env bash
set -euo pipefail

BASE_URL="${BASE_URL:-http://localhost}"
API="${BASE_URL%/}/api/v1"
ADMIN_EMAIL="${ADMIN_EMAIL:-admin@localhost}"
ADMIN_PASSWORD="${ADMIN_PASSWORD:-}"
if [[ -z "$ADMIN_PASSWORD" && -f .env ]]; then ADMIN_PASSWORD="$(sed -n 's/^RUSTSHARE_ADMIN_PASSWORD=//p' .env | tail -n 1)"; fi
[[ -n "$ADMIN_PASSWORD" ]] || { echo 'Missing installed admin credentials.' >&2; exit 1; }
work="$(mktemp -d)"
chmod 700 "$work"
trap 'rm -rf "$work"' EXIT

request() {
  local method="$1" url="$2" jar="$3" headers="$4" body="${5:-}" output="$6" status
  local args=(-sS -X "$method" -b "$jar" -c "$jar" -o "$output" -w '%{http_code}')
  [[ -n "$headers" ]] && args+=(-H "$headers")
  [[ -n "$body" ]] && args+=(-H 'Content-Type: application/json' --data "$body")
  status="$(curl "${args[@]}" "$url")"
  printf '%s' "$status"
}
json() { python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$1" "$2"; }
csrf() { awk -F '\t' '$6 == "rustshare_csrf_token" { print $7 }' "$1" | tail -n 1 | tr -d '\r'; }
expect_status() { [[ "$1" == "$2" ]] || { echo "Installed group acceptance request returned HTTP $1; expected $2." >&2; exit 1; }; }

admin_jar="$work/admin.cookies"
admin_login="$(python3 - "$ADMIN_EMAIL" "$ADMIN_PASSWORD" <<'PY'
import json,sys
print(json.dumps({'email':sys.argv[1],'password':sys.argv[2]}))
PY
)"
expect_status "$(request POST "$API/auth/login" "$admin_jar" 'Content-Type: application/json' "$admin_login" "$work/login.json")" 200
admin_csrf="$(csrf "$admin_jar")"
admin_header="X-Rustshare-Csrf: $(python3 -c 'import urllib.parse,sys; print(urllib.parse.unquote(sys.argv[1]))' "$admin_csrf")"
expect_status "$(request GET "$API/me" "$admin_jar" '' '' "$work/me.json")" 200
tenant="$(json "$work/me.json" tenant_id)"
suffix="$(python3 -c 'import secrets; print(secrets.token_hex(6))')"
synthetic_password="Group-${suffix}-Access!"
create_user() {
  local role="$1" payload
  payload="$(python3 - "$role" "$suffix" "$synthetic_password" <<'PY'
import json,sys
role,suffix,password=sys.argv[1:]
print(json.dumps({'username':f'installed-{role}-{suffix}','email':f'installed-{role}-{suffix}@example.com','password':password,'display_name':f'Installed {role} {suffix}','is_admin':False}))
PY
)"
  expect_status "$(request POST "$API/admin/users" "$admin_jar" "$admin_header" "$payload" "$work/user-$role.json")" 201
}
create_user org-admin
create_user member
org_id="$(json "$work/user-org-admin.json" id)"
member_id="$(json "$work/user-member.json" id)"
for id in "$org_id" "$member_id"; do
  expect_status "$(request POST "$API/admin/organizations/$tenant/administrators/$id" "$admin_jar" "$admin_header" '{}' "$work/grant-$id.json")" 201
done
login_user() {
  local role="$1" email="installed-$1-$suffix@example.com" payload
  payload="$(python3 - "$email" "$synthetic_password" <<'PY'
import json,sys
print(json.dumps({'email':sys.argv[1],'password':sys.argv[2]}))
PY
)"
  expect_status "$(request POST "$API/auth/login" "$work/$role.cookies" 'Content-Type: application/json' "$payload" "$work/login-$role.json")" 200
}
login_user org-admin
login_user member
org_header="X-Rustshare-Csrf: $(python3 -c 'import urllib.parse,sys; print(urllib.parse.unquote(sys.argv[1]))' "$(csrf "$work/org-admin.cookies")")"
member_header="X-Rustshare-Csrf: $(python3 -c 'import urllib.parse,sys; print(urllib.parse.unquote(sys.argv[1]))' "$(csrf "$work/member.cookies")")"
expect_status "$(request POST "$API/organization-admin/groups" "$work/org-admin.cookies" "$org_header" "$(python3 - "$suffix" <<'PY'
import json,sys
print(json.dumps({'name':f'Installed acceptance {sys.argv[1]}','description':'Disposable installed acceptance group'}))
PY
)" "$work/group.json")" 201
group_id="$(json "$work/group.json" id)"
expect_status "$(request POST "$API/organization-admin/groups/$group_id/members" "$work/org-admin.cookies" "$org_header" "{\"user_id\":\"$member_id\"}" "$work/member-added.json")" 204
expect_status "$(request POST "$API/notes" "$work/org-admin.cookies" "$org_header" "$(python3 - "$suffix" <<'PY'
import json,sys
print(json.dumps({'title':f'Installed group note {sys.argv[1]}','content':'synthetic group membership authorization marker'}))
PY
)" "$work/note.json")" 201
note_id="$(json "$work/note.json" id)"
expect_status "$(request POST "$API/files/$note_id/share/group" "$work/org-admin.cookies" "$org_header" "{\"group_id\":\"$group_id\",\"permission\":\"View\"}" "$work/share.json")" 201
expect_status "$(request GET "$API/notes/$note_id" "$work/member.cookies" '' '' "$work/member-access.json")" 200
python3 - "$work/member-access.json" <<'PY'
import json,sys
if 'synthetic group membership authorization marker' not in json.load(open(sys.argv[1])).get('content',''):
    raise SystemExit('group member could not read the shared synthetic note')
PY
expect_status "$(request DELETE "$API/organization-admin/groups/$group_id/members/$member_id" "$work/org-admin.cookies" "$org_header" '' "$work/member-removed.json")" 204
status="$(request GET "$API/notes/$note_id" "$work/member.cookies" '' '' "$work/member-denied.json")"
[[ "$status" == 403 || "$status" == 404 ]] || { echo "Group revocation returned HTTP $status; expected denial." >&2; exit 1; }
if grep -q 'synthetic group membership authorization marker' "$work/member-denied.json"; then echo 'Revoked member response exposed note content.' >&2; exit 1; fi
printf 'INSTALLED_GROUP_ACCEPTANCE_STATUS=passed\nGROUP_MEMBERSHIP_ACCESS=passed\nGROUP_MEMBERSHIP_REVOCATION=passed\n'
