#!/bin/sh
# A silent PipeWire for pipewire-io-test (Linux, a container is fine): PipeWire and WirePlumber on their own session
# bus, and one "Togeda Loop" node: what plays into it comes back out of it, nowhere to hear. Then the command. Needs
# pipewire, wireplumber, dbus; pipewire-jack for the JACK parts.
#
#   native/tests/pipewire-loop.sh build/pipewire-io-test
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
"$@"
