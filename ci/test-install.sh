#!/bin/sh
# Tests ci/install.sh: installs the debug build into a temp DESTDIR,
# checks the file list and the session file, then uninstalls.
set -eu
cd "$(dirname "$0")/.."

cargo build --workspace --bins --locked
dest=$(mktemp -d)
trap 'rm -rf "$dest"' EXIT

DESTDIR=$dest ci/install.sh --no-build --bin-dir target/debug >/dev/null

expected='/etc/pam.d/ri3-lock
/usr/local/bin/ri3
/usr/local/bin/ri3-lock
/usr/local/bin/ri3-run
/usr/local/bin/ri3-settings
/usr/local/bin/ri3-status
/usr/local/bin/ri3-tool
/usr/local/bin/ri3msg
/usr/local/share/bash-completion/completions/ri3-tool
/usr/local/share/doc/ri3/copyright
/usr/local/share/doc/ri3/readme.md
/usr/local/share/fish/vendor_completions.d/ri3-tool.fish
/usr/local/share/wayland-sessions/ri3.desktop
/usr/local/share/xdg-desktop-portal/ri3-portals.conf
/usr/local/share/zsh/site-functions/_ri3-tool'
actual=$(cd "$dest" && find . -type f | sed 's|^\.||' | LC_ALL=C sort)
if [ "$actual" != "$expected" ]; then
    echo "test-install.sh: other files than expected:" >&2
    printf '%s\n' "$actual" >&2
    exit 1
fi
grep -qx 'Exec=/usr/local/bin/ri3' "$dest/usr/local/share/wayland-sessions/ri3.desktop"
grep -q 'COMPLETE' "$dest/usr/local/share/bash-completion/completions/ri3-tool"

DESTDIR=$dest ci/install.sh --uninstall >/dev/null
left=$(cd "$dest" && find . -type f)
if [ -n "$left" ]; then
    echo "test-install.sh: left after --uninstall: $left" >&2
    exit 1
fi
echo "test-install.sh: ok"
