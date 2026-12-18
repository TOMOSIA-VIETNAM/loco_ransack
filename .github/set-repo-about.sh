#!/usr/bin/env bash
# Sets the GitHub "About" box (description, website, topics) of the repository.
# Run once by a maintainer with admin rights: `gh auth login` first.
set -euo pipefail

REPO="${1:-TOMOSIA-VIETNAM/loco_ransack}"

gh repo edit "$REPO" \
  --description "Ransack for Loco / SeaORM: build safe search, filter and sort queries from request params (?q[title_cont]=milk&q[s]=due_on+asc)" \
  --homepage "https://github.com/TOMOSIA-VIETNAM/loco_ransack#readme" \
  --add-topic rust \
  --add-topic loco \
  --add-topic loco-rs \
  --add-topic sea-orm \
  --add-topic ransack \
  --add-topic search \
  --add-topic filter \
  --add-topic query-builder \
  --add-topic axum \
  --enable-issues

echo "Done. Release tags are created with: git tag vX.Y.Z && git push origin vX.Y.Z"
