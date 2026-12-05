#!/bin/sh
# Build the embedded editor that VisionR pins as a release asset.
set -eu
cd "$(git rev-parse --show-toplevel)"
repo=https://github.com/plan-vision/OpenCADStudio.git
head=$(git rev-parse HEAD)
published=$(git ls-remote --exit-code "$repo" refs/heads/main)
if [ "${published%%[[:space:]]*}" != "$head" ] || [ -n "$(git status --porcelain --untracked-files=normal)" ]; then
    echo "Build the clean, published plan-vision/OpenCADStudio main commit." >&2
    exit 1
fi
echo "VisionR editor source: $repo main $head"
if [ "${1:-}" = "--check-source" ]; then exit 0; fi
if [ "$#" -ne 0 ]; then echo "Usage: $0 [--check-source]" >&2; exit 2; fi
exec trunk build --locked --release --public-url /app/ --dist dist/app --html-output index.html web-app.html
