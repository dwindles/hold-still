#!/usr/bin/env bash
# Fast builds for trying a change. Run from the repository folder:
#   bash studio/quick.sh build -p photocraft
#   bash studio/quick.sh test -p photocraft-ui-egui --lib <name>
# The first run compiles everything; later ones only the crates that changed. Releases use studio/env-msvc.sh.
set -e
. studio/env-msvc.sh
command="$1"
shift
exec cargo "$command" --profile quick "$@"
