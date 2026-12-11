#!/bin/sh
# A silent PipeWire for alsa-io-test's round trip (Linux, a container is fine): PipeWire and WirePlumber on their own
# session bus, one "Togeda Loop" node that ALSA's pipewire device plays into and records from (what plays into it
# comes back out of it, nowhere to hear), then the command. Needs pipewire, pipewire-alsa, wireplumber, dbus.
#
#   native/tests/alsa-loop.sh build/alsa-io-test
set -e
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-$(mktemp -d)}"
export DBUS_SESSION_BUS_ADDRESS="$(dbus-daemon --session --fork --print-address)"
pipewire >/dev/null 2>&1 &
sleep 0.5
wireplumber >/dev/null 2>&1 &
sleep 1
pw-cli create-node adapter '{ factory.name=support.null-audio-sink node.name=togeda-loop node.description="Togeda Loop"
  media.class=Audio/Duplex object.linger=true audio.position=[FL FR] }' >/dev/null
sleep 0.5
# ALSA's "pipewire" device plays into and records from it.
PIPEWIRE_NODE=togeda-loop TOGEDA_ALSA_LOOP=pipewire "$@"
