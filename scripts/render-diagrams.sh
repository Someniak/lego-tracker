#!/usr/bin/env bash
# Render docs/arch/**/*.mmd sources to docs/arch/exports/*.svg.
#
# Usage:
#   scripts/render-diagrams.sh          # render/update SVGs in place
#   scripts/render-diagrams.sh --check  # fail if committed SVGs are stale
#
# The renderer is pinned so output is deterministic. Docker is used when mmdc
# is not installed locally; CI always has Docker.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

MERMAID_IMAGE="${MERMAID_IMAGE:-minlag/mermaid-cli:11.4.2}"
CHECK=0
if [[ "${1:-}" == "--check" ]]; then
    CHECK=1
elif [[ $# -gt 0 ]]; then
    echo "usage: $0 [--check]" >&2
    exit 2
fi

mapfile -t SOURCES < <(find docs/arch/architecture docs/arch/flows \
    -maxdepth 1 -type f -name '*.mmd' | sort)
if [[ ${#SOURCES[@]} -eq 0 ]]; then
    echo "no .mmd sources found under docs/arch" >&2
    exit 1
fi

mkdir -p docs/arch/exports

render_one() {
    local src="$1" out="$2"
    if command -v mmdc >/dev/null 2>&1; then
        mmdc -i "$src" -o "$out" -b white >/dev/null
    else
        docker run --rm \
            -v "$ROOT:/data" \
            -w /data \
            "$MERMAID_IMAGE" \
            -i "$src" -o "$out" -b white >/dev/null
    fi
}

if [[ $CHECK -eq 1 ]]; then
    tmp_dir="docs/arch/exports/.check.$$"
    mkdir -p "$tmp_dir"
    trap 'rm -rf "$tmp_dir"' EXIT
    stale=0
    for src in "${SOURCES[@]}"; do
        base="$(basename "$src" .mmd)"
        out="$tmp_dir/$base.svg"
        render_one "$src" "$out"
        committed="docs/arch/exports/$base.svg"
        if [[ ! -f "$committed" ]] || ! cmp -s "$out" "$committed"; then
            echo "stale or missing diagram: $committed (from $src)" >&2
            stale=1
        fi
    done
    if [[ $stale -ne 0 ]]; then
        echo "Run scripts/render-diagrams.sh (or make diagrams) and commit the SVGs." >&2
        exit 1
    fi
    echo "all ${#SOURCES[@]} diagram SVG(s) are current"
else
    for src in "${SOURCES[@]}"; do
        base="$(basename "$src" .mmd)"
        render_one "$src" "docs/arch/exports/$base.svg"
        echo "rendered docs/arch/exports/$base.svg"
    done
fi
