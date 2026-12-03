#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 0 ]]; then
    echo "Usage: $0" >&2
    exit 1
fi

issue_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)

export LC_ALL=C
shopt -s nullglob
files=("$issue_dir"/[0-9][0-9].\ *.md)

if [[ ${#files[@]} -eq 0 ]]; then
    echo "No issue files found." >&2
    exit 1
fi

for file in "${files[@]}"; do
    bash "$issue_dir/create-issue.sh" "$file"
    sleep 1
done
