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
RUNNER_DIR=$CI_HOME/actions-runner
LABEL=togeda-mac
REPO_URL=https://github.com/leonidstern/togeda
PLIST=/Library/LaunchDaemons/app.togeda.ci-runner.plist

say() { printf '\n== %s\n' "$*"; }
as_ci() { sudo -u "$CI_USER" -H env HOME="$CI_HOME" "$@"; }

if [ "${1:-}" = --uninstall ]; then
  say "Stopping the runner service"
  sudo launchctl bootout system "$PLIST" 2>/dev/null || true
  sudo rm -f "$PLIST"
  echo "Stopped. Remove the runner in GitHub › Settings › Actions › Runners and clear CI_RUNNER,"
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
sudo launchctl bootout system "$PLIST" 2>/dev/null || true
as_ci mkdir -p "$RUNNER_DIR"
sudo chmod 644 "$tgz"
as_ci tar -xzf "$tgz" -C "$RUNNER_DIR"
rm -f "$tgz"
echo "Runner $ver"

say "Registering it with $REPO_URL as $LABEL"
(cd "$RUNNER_DIR" && as_ci ./config.sh --unattended --replace --url "$REPO_URL" --token "$TOKEN" \
  --name mac-studio --labels "$LABEL" --work _work)

# What jobs see: the tools above, no sound (the native engine's null output),
# no Homebrew updates mid-job.
as_ci sh -c "cat > '$RUNNER_DIR/.path'" <<EOF
$CI_HOME/.cargo/bin:/opt/homebrew/opt/openssl@3/bin:/opt/homebrew/opt/node@22/bin:/opt/homebrew/opt/postgresql@16/bin:/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin
EOF
as_ci sh -c "cat > '$RUNNER_DIR/.env'" <<EOF
LANG=en_US.UTF-8
DAW_BRIDGE_NATIVE_OUT=null
HOMEBREW_NO_AUTO_UPDATE=1
EOF

say "The service (starts at boot, without anyone logged in; lower priority than your apps)"
# ProcessType Interactive: unset (or Standard), launchd throttles a daemon's CPU, and the
# Bridge's real-time tests (hardware-e2e) then miss their timing. Nice 10 keeps it below your apps.
sudo tee "$PLIST" >/dev/null <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>app.togeda.ci-runner</string>
  <key>UserName</key><string>$CI_USER</string>
  <key>WorkingDirectory</key><string>$RUNNER_DIR</string>
  <key>ProgramArguments</key><array><string>$RUNNER_DIR/run.sh</string></array>
  <key>EnvironmentVariables</key><dict><key>HOME</key><string>$CI_HOME</string><key>PATH</key><string>$(as_ci cat "$RUNNER_DIR/.path")</string></dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>Nice</key><integer>10</integer>
  <key>ProcessType</key><string>Interactive</string>
  <key>StandardOutPath</key><string>$CI_HOME/runner.log</string>
  <key>StandardErrorPath</key><string>$CI_HOME/runner.log</string>
</dict>
</plist>
EOF
sudo launchctl bootstrap system "$PLIST"

say "Done"
echo "The runner 'mac-studio' (label $LABEL) should show Idle in GitHub › Settings › Actions › Runners."
echo "Log: sudo tail -f $CI_HOME/runner.log"
