#!/usr/bin/env bash
# A sound card for Linux machines that have none (CI runners, cloud sessions, Docker): PulseAudio with a null
# sink named "togeda" as the default output, ALSA's "default" routed to it (libasound2-plugins), so Native
# playback (native/io/NativeOutLinux.cpp) plays into it and its monitor (togeda.monitor, the default monitor)
# records what played. native/tests/native-sound-test.cpp records it with parec.
#
#   bash .github/linux-sound.sh            install what's missing (apt, sudo when not root), start, check
#   TOGEDA_SOUND_TEST=1 build/native-sound-test
set -euo pipefail

sudo_() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }

need=()
command -v pulseaudio >/dev/null || need+=(pulseaudio)
command -v pactl >/dev/null || need+=(pulseaudio-utils)
[ -e /usr/include/alsa/asoundlib.h ] || need+=(libasound2-dev)
ls /usr/lib/*/alsa-lib/libasound_module_pcm_pulse.so >/dev/null 2>&1 || need+=(libasound2-plugins)
if [ ${#need[@]} -gt 0 ]; then
  sudo_ apt-get update -qq
  sudo_ env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "${need[@]}" >/dev/null
fi

# ALSA's default goes to PulseAudio (a desktop's own config usually says so already; a bare machine's doesn't).
if ! grep -qs "pulse" "$HOME/.asoundrc" /etc/asound.conf /etc/alsa/conf.d/99-pulse.conf 2>/dev/null; then
  printf 'pcm.!default { type pulse }\nctl.!default { type pulse }\n' > "$HOME/.asoundrc"
fi

if ! pactl info >/dev/null 2>&1; then
  # As root (containers) PulseAudio wants to be told it's fine; no system bus there either.
  extra=()
  [ "$(id -u)" = 0 ] && extra+=(--system=false --disallow-exit)
  pulseaudio -D --exit-idle-time=-1 --log-target=stderr "${extra[@]}" -n \
    -L "module-native-protocol-unix" -L "module-always-sink" 2>/dev/null || true
  for _ in $(seq 50); do pactl info >/dev/null 2>&1 && break; sleep 0.1; done
fi
pactl list short sinks | grep -q "togeda" ||
  pactl load-module module-null-sink sink_name=togeda rate=48000 channels=2 >/dev/null
pactl set-default-sink togeda
pactl set-default-source togeda.monitor
pactl info | grep -E "Server Name|Default Sink|Default Source"
