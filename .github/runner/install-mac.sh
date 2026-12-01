#!/usr/bin/env bash
# Togeda's CI on the Mac Studio (Leo 2026-11-30, "move ci to mac studio",
# option 1 of the CI page): GitHub's own self-hosted runner (actions/runner,
# MIT) as a background service under its own hidden macOS user, togeda-ci,
# so jobs never touch your desktop, apps, focus, plug-ins or sound. Jobs pick
# it when the repo variable CI_RUNNER is togeda-mac; clear the variable and
# everything runs on GitHub again (docs/dev/setup.md, "CI on the Mac Studio").
#
#   bash .github/runner/install-mac.sh <token>    install, or move to a new token
#   bash .github/runner/install-mac.sh --uninstall
#
# Five copies of the runner (Leo 2026-12-01, "run 5", "do recs"), mac-studio-1
# to mac-studio-5, so five jobs run side by side: one runner had pull requests
# waiting up to 43 minutes behind each other and behind the long manual runs.
# Each copy has its own folder (runner-N), service (app.togeda.ci-runner-N) and
# TOGEDA_CI_SLOT (0-4), from which slot.sh gives its jobs their own ports and
# database. Only mac-studio-1 also carries the label togeda-mac-heavy, which
# the long manual jobs (GPUI bench, GPUI editor on a Mac) ask for, so they take
# one copy at most. TOGEDA_CI_RUNNERS=<n> installs another number of copies.
#
# <token>: GitHub › togeda › Settings › Actions › Runners › New self-hosted
# runner › macOS, the value after --token in its ./config.sh line (valid one
# hour). Run it as yourself (an admin) in Terminal: it asks for your password
# once, for the user and the service. Homebrew installs what CI needs and
# isn't there yet: cmake, ninja, node@22, postgresql@16 and openssl@3 (the
# Bridge's update signatures need Ed25519, which macOS's LibreSSL lacks); Rust comes from
# rustup in the togeda-ci user's own home.
set -euo pipefail

CI_USER=togeda-ci
CI_HOME=/Users/$CI_USER
LABEL=togeda-mac
REPO_URL=https://github.com/leonidstern/togeda
COPIES="${TOGEDA_CI_RUNNERS:-5}"
# The single runner from before (actions-runner, app.togeda.ci-runner): stopped on install.
OLD_PLIST=/Library/LaunchDaemons/app.togeda.ci-runner.plist
plist() { echo "/Library/LaunchDaemons/app.togeda.ci-runner-$1.plist"; }

say() { printf '\n== %s\n' "$*"; }
as_ci() { sudo -u "$CI_USER" -H env HOME="$CI_HOME" "$@"; }

if [ "${1:-}" = --uninstall ]; then
  say "Stopping the runner services"
  for f in "$OLD_PLIST" /Library/LaunchDaemons/app.togeda.ci-runner-*.plist; do
    [ -e "$f" ] || continue
    sudo launchctl bootout system "$f" 2>/dev/null || true
    sudo rm -f "$f"
  done
  echo "Stopped. Remove the runners in GitHub › Settings › Actions › Runners and clear CI_RUNNER,"
  echo "then, to delete the user and its files: sudo sysadminctl -deleteUser $CI_USER"
  exit 0
fi

TOKEN="${1:?usage: install-mac.sh <runner token> | --uninstall}"
[ "$(uname -s)" = Darwin ] || { echo "This is for the Mac Studio (macOS)."; exit 1; }
[ "$(uname -m)" = arm64 ] || { echo "Expected Apple silicon (arm64)."; exit 1; }
[ "$(id -u)" -ne 0 ] || { echo "Run it as yourself, not with sudo: Homebrew won't run as root."; exit 1; }

say "Xcode tools"
xcode-select -p >/dev/null 2>&1 || { echo "Install Xcode or its command line tools first: xcode-select --install"; exit 1; }
xcrun --find notarytool >/dev/null || echo "No notarytool: the Mac app builds but can't be notarized here."

say "Homebrew packages"
BREW=/opt/homebrew/bin/brew
[ -x "$BREW" ] || { echo "Homebrew isn't in /opt/homebrew."; exit 1; }
for f in cmake ninja node@22 postgresql@16 openssl@3; do
  "$BREW" list --versions "$f" >/dev/null 2>&1 && echo "$f: there" || HOMEBREW_NO_AUTO_UPDATE=1 "$BREW" install "$f"
done

sudo -v
if ! id "$CI_USER" >/dev/null 2>&1; then
  say "The $CI_USER user (hidden, no login, not an admin)"
  sudo sysadminctl -addUser "$CI_USER" -fullName "Togeda CI" -shell /bin/zsh -home "$CI_HOME" \
    -password "$(openssl rand -base64 24)" >/dev/null 2>&1
  sudo createhomedir -c -u "$CI_USER" >/dev/null
  sudo dscl . create "/Users/$CI_USER" IsHidden 1
fi

say "Rust (rustup in $CI_HOME)"
if [ ! -x "$CI_HOME/.cargo/bin/rustup" ]; then
  curl -fsSL https://sh.rustup.rs -o /tmp/rustup-init.sh
  as_ci sh /tmp/rustup-init.sh -y --profile minimal --no-modify-path >/dev/null
  rm -f /tmp/rustup-init.sh
fi

say "GitHub's runner (latest release, checked against its SHA-256)"
rel=$(curl -fsSL https://api.github.com/repos/actions/runner/releases/latest)
ver=$(printf %s "$rel" | sed -n 's/.*"tag_name": *"v\([^"]*\)".*/\1/p' | head -1)
sha=$(printf %s "$rel" | tr -d '\r' | sed -n 's/.*BEGIN SHA osx-arm64 -->\([0-9a-f]\{64\}\)<!-- END SHA osx-arm64.*/\1/p' | head -1)
[ -n "$ver" ] && [ -n "$sha" ] || { echo "Couldn't read the runner's latest release."; exit 1; }
tgz=/tmp/actions-runner-osx-arm64-$ver.tar.gz
curl -fsSL -o "$tgz" "https://github.com/actions/runner/releases/download/v$ver/actions-runner-osx-arm64-$ver.tar.gz"
[ "$(shasum -a 256 "$tgz" | cut -d' ' -f1)" = "$sha" ] || { echo "SHA-256 doesn't match the release's."; rm -f "$tgz"; exit 1; }
sudo chmod 644 "$tgz"
echo "Runner $ver"

# The single runner from before goes: its jobs now run on the copies. (Remove "mac-studio" in
# GitHub › Settings › Actions › Runners; GitHub also drops an offline runner by itself after 14 days.)
if [ -e "$OLD_PLIST" ]; then
  say "Stopping the old single runner"
  sudo launchctl bootout system "$OLD_PLIST" 2>/dev/null || true
  sudo rm -f "$OLD_PLIST"
fi

PATHS="$CI_HOME/.cargo/bin:/opt/homebrew/opt/openssl@3/bin:/opt/homebrew/opt/node@22/bin:/opt/homebrew/opt/postgresql@16/bin:/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
for n in $(seq "$COPIES"); do
  name=mac-studio-$n
  dir=$CI_HOME/runner-$n
  labels=$LABEL
  [ "$n" = 1 ] && labels="$LABEL,$LABEL-heavy"
  say "$name ($labels)"
  sudo launchctl bootout system "$(plist "$n")" 2>/dev/null || true
  as_ci mkdir -p "$dir"
  as_ci tar -xzf "$tgz" -C "$dir"
  (cd "$dir" && as_ci ./config.sh --unattended --replace --url "$REPO_URL" --token "$TOKEN" \
    --name "$name" --labels "$labels" --work _work)

  # What jobs see: the tools above, no sound (the native engine's null output),
  # no Homebrew updates mid-job, and this copy's slot (slot.sh: ports, database) and its own
  # toolchains (one shared ~/.rustup let one job's install pull rustc from under another's build).
  printf '%s\n' "$PATHS" | as_ci sh -c "cat > '$dir/.path'"
  as_ci sh -c "cat > '$dir/.env'" <<EOF
LANG=en_US.UTF-8
DAW_BRIDGE_NATIVE_OUT=null
HOMEBREW_NO_AUTO_UPDATE=1
TOGEDA_CI_SLOT=$((n - 1))
RUSTUP_HOME=$CI_HOME/.rustup-$((n - 1))
EOF

  # Starts at boot, without anyone logged in; lower priority than your apps.
  # ProcessType Interactive: unset (or Standard), launchd throttles a daemon's CPU, and the
  # Bridge's real-time tests (hardware-e2e) then miss their timing. Nice 10 keeps it below your apps.
  sudo tee "$(plist "$n")" >/dev/null <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>app.togeda.ci-runner-$n</string>
  <key>UserName</key><string>$CI_USER</string>
  <key>WorkingDirectory</key><string>$dir</string>
  <key>ProgramArguments</key><array><string>$dir/run.sh</string></array>
  <key>EnvironmentVariables</key><dict><key>HOME</key><string>$CI_HOME</string><key>PATH</key><string>$PATHS</string></dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>Nice</key><integer>10</integer>
  <key>ProcessType</key><string>Interactive</string>
  <key>StandardOutPath</key><string>$CI_HOME/runner-$n.log</string>
  <key>StandardErrorPath</key><string>$CI_HOME/runner-$n.log</string>
</dict>
</plist>
EOF
  sudo launchctl bootstrap system "$(plist "$n")"
done
rm -f "$tgz"

say "Done"
echo "mac-studio-1 to mac-studio-$COPIES (label $LABEL) should show Idle in GitHub › Settings › Actions › Runners."
echo "Remove the old 'mac-studio' there if it still shows (Offline)."
echo "Logs: sudo tail -f $CI_HOME/runner-1.log (one per copy)"
