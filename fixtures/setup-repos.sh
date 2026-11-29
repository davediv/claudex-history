#!/bin/sh
# Creates the fixture folders that the synthetic sessions record as their
# working folders (see fixtures/README.md, "Fixture repositories").
#
#   sh fixtures/setup-repos.sh            create them (idempotent)
#   sh fixtures/setup-repos.sh --remove   delete them
#
# Everything is created under one fixed root outside the repository:
#
#   /tmp/claudex-fixtures/quartz-app            git repo, branch main, with packages/api/
#   /tmp/claudex-fixtures/quartz-app-feature    linked worktree of quartz-app, branch feature/search
#   /tmp/claudex-fixtures/harbor-cli            git repo, branch main
#   /tmp/claudex-fixtures/scratch-notes         plain folder, not in git
#
# Two folders the sessions name are never created, on purpose:
#   /tmp/claudex-fixtures/gone-project, /tmp/claudex-fixtures/quartz-app-old-clone
#
# On macOS /tmp is a symlink to /private/tmp; the sessions record the /tmp form.
# The script never writes inside the repository tree, and it ignores the
# caller's git configuration so the commits are the same on every machine.
set -eu

ROOT=/tmp/claudex-fixtures
STAMP="$ROOT/.claudex-fixtures"
VERSION=1

fixture_git() {
  GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null GIT_CONFIG_NOSYSTEM=1 \
  GIT_AUTHOR_NAME="Fixture Author" GIT_AUTHOR_EMAIL="fixture@example.com" \
  GIT_COMMITTER_NAME="Fixture Author" GIT_COMMITTER_EMAIL="fixture@example.com" \
  GIT_AUTHOR_DATE="2026-11-01T12:00:00Z" GIT_COMMITTER_DATE="2026-11-01T12:00:00Z" \
    git -c init.defaultBranch=main -c commit.gpgsign=false -c core.hooksPath=/dev/null "$@"
}

remove_root() {
  if [ -e "$ROOT" ] && [ ! -f "$STAMP" ]; then
    echo "error: $ROOT exists but was not created by this script; remove it yourself" >&2
    exit 1
  fi
  rm -rf "$ROOT"
}

if [ "${1:-}" = "--remove" ]; then
  remove_root
  echo "removed $ROOT"
  exit 0
fi

if [ -f "$STAMP" ] && [ "$(cat "$STAMP")" = "complete $VERSION" ]; then
  echo "fixture folders already set up in $ROOT"
  exit 0
fi

# A stamp that is missing its "complete" line means an earlier run stopped
# half way: start again from nothing.
remove_root
mkdir -p "$ROOT"
echo "incomplete $VERSION" > "$STAMP"

# quartz-app: a repository with a subfolder and a linked worktree.
Q="$ROOT/quartz-app"
mkdir -p "$Q/src/search" "$Q/packages/api/src"
printf '# quartz-app\n\nSynthetic fixture repository.\n' > "$Q/README.md"
printf 'export function rank(notes) {\n  return [...notes].sort((a, b) => b.score - a.score);\n}\n' > "$Q/src/search/rank.ts"
printf 'export const routes = [];\n' > "$Q/packages/api/src/routes.ts"
fixture_git -C "$ROOT" init -q --template= quartz-app
fixture_git -C "$Q" remote add origin https://example.com/fixtures/quartz-app.git
fixture_git -C "$Q" add -A
fixture_git -C "$Q" commit -q -m "Initial fixture commit"
fixture_git -C "$Q" branch feature/search
fixture_git -C "$Q" worktree add -q "$ROOT/quartz-app-feature" feature/search

# harbor-cli: a second repository.
H="$ROOT/harbor-cli"
mkdir -p "$H/config"
printf '# harbor-cli\n\nSynthetic fixture repository.\n' > "$H/README.md"
printf '[server]\nport = 8080\n' > "$H/config/harbor.toml"
fixture_git -C "$ROOT" init -q --template= harbor-cli
fixture_git -C "$H" remote add origin https://example.com/fixtures/harbor-cli.git
fixture_git -C "$H" add -A
fixture_git -C "$H" commit -q -m "Initial fixture commit"

# scratch-notes: a folder outside git.
S="$ROOT/scratch-notes"
mkdir -p "$S"
printf 'Notes for the fixture corpus.\nTODO: merge duplicates\n' > "$S/notes.md"
printf 'TODO: archive old notes\n' > "$S/todo.md"

echo "complete $VERSION" > "$STAMP"
echo "fixture folders created in $ROOT"
