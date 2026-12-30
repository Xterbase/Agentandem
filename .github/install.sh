#!/bin/bash
# Installs the release build in releases/latest/download with the lines from the README, then opens the board.
# The addresses are stand-ins: a local server, and also local files, for trying a build by hand before it is released.
set -eu
version="agentandem $(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | tr -d '\r' | head -1)"
site=http://127.0.0.1:8765
work=$(mktemp -d)
export AGENTANDEM_HOME="$work/home"

cp install.sh install.ps1 releases/latest/download/
"$(command -v python3 || command -v python)" .github/release.py releases/latest/download 8765 2>/dev/null &
server=$!
trap 'kill $server ${board:-} 2>/dev/null || true' EXIT
for _ in $(seq 60); do curl -fsS -o /dev/null "$site/install.sh" 2>/dev/null && break; sleep 1; done

if [ "$(uname -s)" = Darwin ]; then
  program=$HOME/.local/bin/agentandem
  # a link to a source build is replaced, and the build itself stays
  mkdir -p "$HOME/.local/bin"
  echo 'source build' > "$work/build"
  ln -sf "$work/build" "$program"
  # a new user's terminal; the shells of these computers are set up differently
  export SHELL=/bin/zsh PATH=/usr/bin:/bin:/usr/sbin:/sbin
  curl -fsSL "$site/install.sh" | AGENTANDEM_RELEASES=$site/releases sh
  [ ! -L "$program" ]
  grep -qx 'source build' "$work/build"
  curl -fsSL "file://$PWD/install.sh" | AGENTANDEM_RELEASES=file://$PWD/releases sh
  # what a new terminal finds
  found=$(env -i HOME="$HOME" /bin/zsh -lc 'command -v agentandem; agentandem --version')
  [ "$found" = "$program
$version" ]
else
  program=$(cygpath "$LOCALAPPDATA")/agentandem/agentandem.exe
  export AGENTANDEM_HOME=$(cygpath -w "$work/home")
  export AGENTANDEM_RELEASES=$site/releases
  for shell in powershell pwsh; do
    rm -rf "$(dirname "$program")"
    $shell -NoProfile -Command "\$ErrorActionPreference = 'Stop'; irm $site/install.ps1 | iex; agentandem --version" | tr -d '\r' | tee "$work/said"
    [ "$(tail -1 "$work/said")" = "$version" ]
  done
  # only Windows PowerShell opens file addresses
  here=file:///$(cygpath -m "$PWD")
  AGENTANDEM_RELEASES=$here/releases powershell -NoProfile -Command "\$ErrorActionPreference = 'Stop'; irm '$here/install.ps1' | iex"
  # what a new terminal finds
  powershell -NoProfile -Command "[Environment]::GetEnvironmentVariable('Path', 'User')" | grep -qF 'AppData\Local\agentandem'
fi
[ "$("$program" --version | tr -d '\r')" = "$version" ]

"$program" show --no-open &
board=$!
for _ in $(seq 30); do [ -s "$work/home/address" ] && break; sleep 1; done
curl -fsS -o "$work/page.html" "$(cat "$work/home/address")"
grep -q '<title>Agentandem</title>' "$work/page.html"
echo "installed $version"
