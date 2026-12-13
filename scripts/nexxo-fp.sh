#!/usr/bin/env bash
# nexxo-fp: aac782da
# Stamp or verify the AGENTS.md fingerprint marker.
#
#   scripts/nexxo-fp.sh <file>...        stamp each file
#   scripts/nexxo-fp.sh --check [file]   verify (default: every tracked + untracked file)
#
# The marker is the first 8 hex of SHA-256("<candidate code>:<repo relative path>"),
# so it depends on the path only, never on the content.
set -euo pipefail

CODE="NX-9155410194312612"
ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"

# Files that cannot carry a comment without changing meaning.
exempt() {
	case "${1##*/}" in
	LICENSE | LICENSE.* | *.json | *.lock | bun.lock | package-lock.json) return 0 ;;
	*.png | *.jpg | *.jpeg | *.webp | *.ico | *.gif | *.pdf | *.woff | *.woff2 | *.ttf) return 0 ;;
	esac
	return 1
}

# Print the exact marker line for a path, or nothing when the file is exempt.
marker_for() {
	local f="$1" open close=""
	exempt "$f" && return 0
	case "$f" in
	Dockerfile | Dockerfile.* | *.sh | *.bash | *.py | *.rb | *.yml | *.yaml | *.toml | *.conf | *.env | .env.example | .gitignore | .dockerignore | Makefile | *.mk)
		open='#' ;;
	*.rs | *.ts | *.js | *.mjs | *.cjs | *.go | *.java | *.kt) open='//' ;;
	*.css | *.scss) open='/*' close=' */' ;;
	*.sql) open='--' ;;
	*.html | *.md | *.svelte | *.svg) open='<!--' close=' -->' ;;
	*) return 0 ;;
	esac
	printf '%s nexxo-fp: %s%s' "$open" "$(hash_for "$f")" "$close"
}

hash_for() {
	if command -v shasum >/dev/null 2>&1; then
		printf '%s' "$CODE:$1" | shasum -a 256 | cut -c1-8
	else
		printf '%s' "$CODE:$1" | sha256sum | cut -c1-8
	fi
}

marker_re='^[[:space:]]*(//|#|/\*|<!--|--)[[:space:]]*nexxo-fp:'

stamp() {
	local f="$1" line tmp
	line="$(marker_for "$f")"
	[ -n "$line" ] || return 0
	[ -f "$f" ] || { echo "missing: $f" >&2; return 1; }
	tmp="$(mktemp)"
	if head -n1 -- "$f" | grep -q '^#!'; then
		head -n1 -- "$f" >"$tmp"
		tail -n +2 -- "$f" | grep -vE "$marker_re" >"$tmp.rest" || true
	else
		: >"$tmp"
		grep -vE "$marker_re" -- "$f" >"$tmp.rest" || true
	fi
	printf '%s\n' "$line" >>"$tmp"
	cat "$tmp.rest" >>"$tmp"
	# Write in place so the file keeps its mode and inode.
	cat "$tmp" >"$f"
	rm -f "$tmp" "$tmp.rest"
	echo "stamped: $f"
}

check() {
	local f="$1" want got
	want="$(marker_for "$f")"
	[ -n "$want" ] || return 0
	[ -f "$f" ] || return 0
	got="$(head -n3 -- "$f" | grep -E "$marker_re" | head -n1)"
	if [ "$got" = "$want" ]; then return 0; fi
	printf 'FAIL %s\n  want: %s\n  got:  %s\n' "$f" "$want" "${got:-<none>}"
	return 1
}

mode=stamp
if [ "${1:-}" = "--check" ]; then
	mode=check
	shift
fi

files=()
for f in "$@"; do files+=("$f"); done
if [ ${#files[@]} -eq 0 ]; then
	while IFS= read -r f; do files+=("$f"); done < <(git ls-files -co --exclude-standard)
fi

fail=0
for f in "${files[@]}"; do
	"$mode" "$f" || fail=1
done

if [ "$mode" = check ]; then
	if [ "$fail" -ne 0 ]; then
		echo "fingerprint check failed" >&2
		exit 1
	fi
	echo "fingerprints ok (${#files[@]} files)"
fi
