#!/bin/sh
# Check the markdown documents of the repository by the rules of
# docs/rules/markdown.md: the line breaks that rumdl makes, and the
# relative links. CI runs it with the rumdl version of
# .github/workflows/ci.yml; another version can break lines in another
# way.
#
# Usage: scripts/check-md.sh        check, change no file
#        scripts/check-md.sh --fix  format each document, then check
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

# rumdl with the settings of docs/rules/markdown.md, over each tracked
# markdown file (also a name with spaces).
rumdl_each() {
    git ls-files -z '*.md' | xargs -0 rumdl fmt "$@" --no-config \
        --enable MD013 \
        --config 'MD013.line-length = 75' \
        --config 'MD013.reflow = true' \
        --config 'MD013.reflow-mode = "normalize"'
}

if [ "${1:-}" = "--fix" ]; then
    rumdl_each >/dev/null 2>&1
fi

# The check prints each line that it would change. Its other output
# (the long lines in code blocks and tables that rumdl cannot break, and
# the notes on inline settings) is not a failure.
if ! out=$(rumdl_each --check 2>&1); then
    printf '%s\n' "$out" | grep -v -e '^\[inline config warning\]' >&2
    echo "check-md: run scripts/check-md.sh --fix" >&2
    exit 1
fi

python3 -I scripts/check-md-links.py "$root"
