#!/usr/bin/env bash
# A sound card for Linux machines that have none (CI runners, cloud sessions, Docker): PipeWire, as Ubuntu's
# desktop runs it, with a null sink named "togeda" as the default output. ALSA's "default" goes to PipeWire
# (pipewire-alsa), so Native playback (native/io/NativeOutLinux.cpp) plays into the sink, and its monitor
# (togeda.monitor, the default source) records what played: native/tests/native-sound-test.cpp records it
# with parec through pipewire-pulse.
#
# PipeWire, not PulseAudio: PulseAudio's null sink renders up to 2 s ahead and starves ALSA clients with a
# DAW's small buffers (writes stalled for seconds at 256 frames); PipeWire's runs them on time.
#
#   bash .github/linux-sound.sh            install what's missing (apt, sudo when not root), start, check
#   TOGEDA_SOUND_TEST=1 build/native-sound-test
#
# A machine whose sound server already runs only gets the sink, set as the default output and source.
set -euo pipefail

sudo_() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }

need=()
command -v pipewire >/dev/null || need+=(pipewire)
command -v pipewire-pulse >/dev/null || need+=(pipewire-pulse)
command -v wireplumber >/dev/null || need+=(wireplumber)
[ -e /usr/share/alsa/alsa.conf.d/50-pipewire.conf ] || need+=(pipewire-alsa)
command -v pactl >/dev/null || need+=(pulseaudio-utils)
command -v dbus-daemon >/dev/null || need+=(dbus)
[ -e /usr/include/alsa/asoundlib.h ] || need+=(libasound2-dev)
if [ ${#need[@]} -gt 0 ]; then
  sudo_ apt-get update -qq
  sudo_ env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "${need[@]}" >/dev/null
fi

if ! pactl info >/dev/null 2>&1; then
  export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/tmp/togeda-sound-$(id -u)}"
  mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
  # Later steps (GitHub Actions) find the servers through the same folder.
  [ -n "${GITHUB_ENV:-}" ] && echo "XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR" >> "$GITHUB_ENV"
  log="$XDG_RUNTIME_DIR/log"
  mkdir -p "$log"
  nohup pipewire > "$log/pipewire.log" 2>&1 &
  sleep 0.3
  # WirePlumber (the session manager: links streams, keeps the default sink) needs a session bus.
  if [ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ]; then
    DBUS_SESSION_BUS_ADDRESS=$(dbus-daemon --session --fork --print-address=1 --address="unix:path=$XDG_RUNTIME_DIR/bus")
    export DBUS_SESSION_BUS_ADDRESS
  fi
  nohup wireplumber > "$log/wireplumber.log" 2>&1 &
  nohup pipewire-pulse > "$log/pipewire-pulse.log" 2>&1 &
  for _ in $(seq 50); do pactl info >/dev/null 2>&1 && break; sleep 0.1; done
fi
# Right after it starts the server may still refuse modules ("Not supported") for a moment.
for _ in $(seq 30); do
  pactl list short sinks | grep -q "togeda" && break
  pactl load-module module-null-sink sink_name=togeda rate=48000 channels=2 >/dev/null 2>&1 || sleep 0.2
done
pactl set-default-sink togeda
pactl set-default-source togeda.monitor
pactl info | grep -E "Server Name|Default Sink|Default Source"
