#!/bin/sh
# A stand-in togeda-picture for the parity run: its answers come from fake-picture.mjs (made-up numbers from a small
# JSON "video" file; stills, sheets and renders are text files).
exec node "$(dirname "$0")/fake-picture.mjs" "$@"
