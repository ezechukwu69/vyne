#!/bin/sh
# The executable of Vyne Board.app: Vyne's own binary, four folders up from the stub's
# MacOS folder, run as `vyne board`. See scripts/package-macos.sh.
exec "$(dirname "$0")/../../../../MacOS/vyne" board "$@"
