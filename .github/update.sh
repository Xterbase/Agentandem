#!/bin/bash
# Installs this version and updates it to a newer build through the page's API, as the update button does.
set -eu
case "$(uname -s)" in
  Darwin) name=agentandem-macos-$(uname -m) end='' program=$HOME/.local/bin/agentandem ;;
  *) name=agentandem-windows-x86_64.exe end=.exe program=$(cygpath "$LOCALAPPDATA")/agentandem/agentandem.exe ;;
esac
work=$(mktemp -d)
export AGENTANDEM_HOME="$work/home" AGENTANDEM_RELEASES=http://127.0.0.1:8765/releases
python=$(command -v python3 || command -v python)
[ -z "$end" ] || AGENTANDEM_HOME=$(cygpath -w "$work/home")

sum=$(command -v sha256sum || echo shasum -a 256)  # Git Bash on Windows has no shasum

release() { # VERSION
  cp "target/debug/agentandem$end" "$work/$name"
  (cd "$work" && $sum "$name" > "$name.sha256")
  echo "$1" > "$work/latest"
}
state() { curl -fsS -m 5 -H "X-Agentandem-Token: $token" "$page/api/state?session=0&after=0"; }
until_has() { # TEXT
  for _ in $(seq 30); do state 2>/dev/null | grep -qF "$1" && return; sleep 1; done
  echo "never saw $1" >&2; state >&2; cat "$work/log" >&2; exit 1
}

finish() {
  kill "$releases" 2>/dev/null || true
  if [ -n "$end" ]; then taskkill //F //IM agentandem.exe > /dev/null 2>&1 || true; else kill ${board:-} 2>/dev/null || true; fi
  [ ! -f Cargo.toml.bak ] || { mv Cargo.toml.bak Cargo.toml; cp "$work/Cargo.lock" Cargo.lock; }
}

"$python" .github/release.py "$work" 8765 2>/dev/null &
releases=$!
trap finish EXIT
for _ in $(seq 60); do curl -fsS -o /dev/null "$AGENTANDEM_RELEASES/tag/" 2>/dev/null && break; sleep 1; done  # slow to start on macOS
now=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo build
release "$now"
if [ -z "$end" ]; then sh install.sh; else powershell -NoProfile -Command "Get-Content -Raw install.ps1 | iex"; fi

cp Cargo.lock "$work/Cargo.lock"
sed -i.bak "s/^version = \"$now\"/version = \"99.0.0\"/" Cargo.toml
cargo build
release 99.0.0

"$program" show --no-open > "$work/log" 2>&1 &
board=$!
for _ in $(seq 30); do [ -s "$work/home/address" ] && break; sleep 1; done
address=$(cat "$work/home/address")
page=${address%%/#*} token=${address##*#}
until_has '"version":"99.0.0"'
state | grep -qF "\"version\":\"$now\""
curl -fsS -H "X-Agentandem-Token: $token" -d '{}' "$page/api/update"
until_has '"installing":false,"problem":null,"version":null'
state | grep -qF '"version":"99.0.0"'  # the same address and token still work
[ "$(cat "$work/home/address")" = "$address" ]
"$program" --version | grep -qF 99.0.0
echo "updated $now to 99.0.0"
