#!/bin/sh
# A stand-in plug-in host for the parity run (TOGEDA_PLUGIN_HOST): see fake-host.mjs.
exec node "$(dirname "$0")/fake-host.mjs" "$@"
