#!/bin/sh
# check-staged-secrets — refuse a commit that would publish a credential.
#
# protects: the Workflowy API key and any other credential, in a public repo.
# reads:    the staged file list and the staged diff (git diff --cached).
# blind_to: secrets whose value this machine does not hold and whose shape
#           matches none of the patterns below; anything already committed
#           (scan history separately); a commit made with --no-verify.
#
# Run with --self-test to prove it goes red.
set -e
root=$(git rev-parse --show-toplevel)

key_value() {
  if [ -n "$WORKFLOWY_API_KEY" ]; then printf '%s' "$WORKFLOWY_API_KEY"; return; fi
  [ -f "$root/.env" ] && sed -n 's/^[[:space:]]*WORKFLOWY_API_KEY[[:space:]]*=[[:space:]]*["'\'']\{0,1\}\([^"'\''[:space:]#]*\).*/\1/p' "$root/.env" | head -1
}

check() { # $1 = staged file list, $2 = staged diff (added lines only)
  status=0
  bad_files=$(printf '%s\n' "$1" | grep -E '(^|/)\.env($|\.)' | grep -v '\.env\.example$' || true)
  if [ -n "$bad_files" ]; then
    echo "check-staged-secrets: FAIL — an env file is staged:" >&2
    printf '  %s\n' $bad_files >&2; status=1
  fi
  key=$(key_value)
  if [ -n "$key" ] && [ ${#key} -ge 12 ] && printf '%s' "$2" | grep -F -q -- "$key"; then
    echo "check-staged-secrets: FAIL — the configured WORKFLOWY_API_KEY appears in the staged diff (value not shown)" >&2
    status=1
  fi
  if printf '%s' "$2" | grep -E -q 'Bearer [A-Za-z0-9._~+/-]{20,}|-----BEGIN [A-Z ]*PRIVATE KEY|gh[pousr]_[A-Za-z0-9]{30,}|FlyV1 [A-Za-z0-9+/=]{20,}|\bsk-[A-Za-z0-9]{20,}'; then
    echo "check-staged-secrets: FAIL — a credential-shaped string is staged:" >&2
    printf '%s' "$2" | grep -E -n -o 'Bearer [A-Za-z0-9._~+/-]{6}|-----BEGIN [A-Z ]*PRIVATE KEY|gh[pousr]_[A-Za-z0-9]{4}|FlyV1 [A-Za-z0-9+/=]{4}|\bsk-[A-Za-z0-9]{4}' | sed 's/$/…/' >&2
    status=1
  fi
  return $status
}

if [ "$1" = "--self-test" ]; then
  WORKFLOWY_API_KEY="selftest-key-0123456789"; export WORKFLOWY_API_KEY
  check "src/a.rs" "+let x = 1;" || { echo "self-test FAIL: clean change refused"; exit 1; }
  ! check ".env" "+x" 2>/dev/null || { echo "self-test FAIL: staged .env passed"; exit 1; }
  ! check "src/a.rs" "+k=selftest-key-0123456789" 2>/dev/null || { echo "self-test FAIL: key passed"; exit 1; }
  # The fixture is assembled at run time so this file never carries a
  # token-shaped literal for the guard to refuse in its own commit.
  tok="abcdefghijklmnop""qrstuvwxyz012345"
  ! check "src/a.rs" "+Authorization: Bear""er $tok" 2>/dev/null || { echo "self-test FAIL: bearer passed"; exit 1; }
  check ".env.example" "+WORKFLOWY_API_KEY=your-key-here" || { echo "self-test FAIL: .env.example refused"; exit 1; }
  echo "check-staged-secrets: self-test OK (clean passes; env file, key value and bearer token refused)"
  exit 0
fi

files=$(git -C "$root" diff --cached --name-only --diff-filter=ACMR)
diff=$(git -C "$root" diff --cached -U0 --no-color --diff-filter=ACMR | grep '^+' | grep -v '^+++' || true)
check "$files" "$diff"
