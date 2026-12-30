#!/bin/sh
# Installs or updates agentandem on macOS: puts one program in ~/.local/bin.
set -eu

base=${AGENTANDEM_RELEASES:-https://github.com/Xterbase/Agentandem/releases}/latest/download
[ "$(uname -s)" = Darwin ] || { echo "macOS 전용입니다. Windows는 install.ps1을 쓰세요." >&2; exit 1; }
# a terminal running under Rosetta says x86_64 on Apple Silicon too
[ "$(uname -m)" = arm64 ] || [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ] ||
  { echo "Apple Silicon Mac(M1 이상)만 지원합니다. Intel Mac은 지원하지 않습니다." >&2; exit 1; }
name=agentandem-macos-arm64
bin=$HOME/.local/bin
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

curl -fsSL "$base/$name" -o "$work/$name"
curl -fsSL "$base/$name.sha256" -o "$work/$name.sha256"
(cd "$work" && shasum -a 256 -c "$name.sha256" >/dev/null) || { echo "받은 파일이 손상되었습니다." >&2; exit 1; }

mkdir -p "$bin"
chmod 755 "$work/$name"
version=$("$work/$name" --version) || { echo "받은 프로그램이 이 컴퓨터에서 실행되지 않습니다." >&2; exit 1; }
# next to the old one first, so that a running program is replaced in one step
mv -f "$work/$name" "$bin/agentandem.new"
mv -f "$bin/agentandem.new" "$bin/agentandem"
echo "설치했습니다: $version"

case ":$PATH:" in
  *":$bin:"*) echo "실행: agentandem show" ;;
  *)
    case "${SHELL:-}" in */bash) profile=$HOME/.bash_profile ;; *) profile=$HOME/.zprofile ;; esac
    line='export PATH="$HOME/.local/bin:$PATH"'
    grep -qxF "$line" "$profile" 2>/dev/null || printf '\n%s\n' "$line" >> "$profile"
    echo "$profile 에 PATH를 추가했습니다. 터미널을 새로 열고 실행하세요: agentandem show"
    ;;
esac
