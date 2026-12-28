#!/bin/sh
# With no arguments, run from the project directory to check ./rackfinch.
# Pass a command to run it with the fixture's four SSH aliases instead.
set -eu
exec python3 "$(dirname -- "$0")/ssh-loopback.py" "$@"
