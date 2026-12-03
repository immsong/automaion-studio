#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 ]]; then
    echo "Usage: $0 <issue.md>" >&2
    exit 1
fi

issue_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
file=$1
[[ -f "$file" ]] || file="$issue_dir/$1"

if [[ ! -f "$file" ]]; then
    echo "Issue file not found: $1" >&2
    exit 1
fi

heading=$(head -n 1 < "$file")
heading=${heading%$'\r'}
if [[ "$heading" != '# '* || -z "${heading#\# }" ]]; then
    echo "Expected '# Issue title' on the first line." >&2
    exit 1
fi

title=${heading#\# }
body=$(awk 'NR > 1 { sub(/\r$/, ""); if (NR == 2 && $0 == "") next; print }' "$file")

if [[ -z "$body" ]]; then
    echo "Issue body is empty." >&2
    exit 1
fi

cd -- "$issue_dir/.."
gh issue create --title "$title" --body "$body"
