#!/bin/sh
# Builds ri3 and installs it for all users, the same files as the Debian
# package, under $PREFIX (default /usr/local). See spec/installation.md.
#
#   ci/install.sh                 build the release and install it (asks sudo)
#   ci/install.sh --uninstall     remove what it installed
#   ci/install.sh --no-build      install the binaries already built
#   ci/install.sh --bin-dir DIR   take the binaries from DIR (default target/release)
#
# DESTDIR=<dir> installs below <dir> and needs no sudo (for tests).
set -eu

cd "$(dirname "$0")/.."

PREFIX=${PREFIX:-/usr/local}
DESTDIR=${DESTDIR:-}
build=1
uninstall=0
bindir=target/release
while [ $# -gt 0 ]; do
    case $1 in
    --uninstall) uninstall=1 ;;
    --no-build) build=0 ;;
    --bin-dir)
        bindir=${2:?--bin-dir needs a directory}
        shift
        ;;
    -h | --help)
        sed -n '2,11s/^# \{0,1\}//p' "$0"
        exit 0
        ;;
    *)
        echo "install.sh: unknown argument $1; see --help" >&2
        exit 2
        ;;
    esac
    shift
done

PROGRAMS="ri3 ri3msg ri3-status ri3-run ri3-lock ri3-settings ri3-tool"
PAM=/etc/pam.d/ri3-lock
share=$PREFIX/share
# Each shell reads these by itself; ri3-tool knows them too
# (crates/ri3-tool/src/commands/completions.rs).
BASH_COMPLETION=$share/bash-completion/completions/ri3-tool
ZSH_COMPLETION=$share/zsh/site-functions/_ri3-tool
FISH_COMPLETION=$share/fish/vendor_completions.d/ri3-tool.fish
SESSION=$share/wayland-sessions/ri3.desktop
PORTALS=$share/xdg-desktop-portal/ri3-portals.conf
DOC=$share/doc/ri3

SUDO=
if [ -z "$DESTDIR" ] && [ "$(id -u)" != 0 ]; then
    SUDO=sudo
fi

if [ "$uninstall" = 1 ]; then
    for p in $PROGRAMS; do
        $SUDO rm -f "$DESTDIR$PREFIX/bin/$p"
    done
    $SUDO rm -f "$DESTDIR$SESSION" "$DESTDIR$PORTALS" "$DESTDIR$BASH_COMPLETION" \
        "$DESTDIR$ZSH_COMPLETION" "$DESTDIR$FISH_COMPLETION" \
        "$DESTDIR$DOC/readme.md" "$DESTDIR$DOC/copyright"
    $SUDO rmdir "$DESTDIR$DOC" 2>/dev/null || true
    # The PAM file only as installed; an edited one stays.
    if cmp -s crates/ri3-lock/pam.d/ri3-lock "$DESTDIR$PAM"; then
        $SUDO rm -f "$DESTDIR$PAM"
    fi
    echo "Removed ri3 from $DESTDIR$PREFIX."
    exit 0
fi

if [ "$build" = 1 ]; then
    cargo build --release --workspace --locked
fi
for p in $PROGRAMS; do
    [ -x "$bindir/$p" ] || { echo "install.sh: $bindir/$p is not built" >&2; exit 1; }
done

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
sed "s|^Exec=.*|Exec=$PREFIX/bin/ri3|" crates/ri3-tool/data/ri3.desktop >"$stage/ri3.desktop"
COMPLETE=bash "$bindir/ri3-tool" >"$stage/ri3-tool.bash"
COMPLETE=zsh "$bindir/ri3-tool" >"$stage/_ri3-tool"
COMPLETE=fish "$bindir/ri3-tool" >"$stage/ri3-tool.fish"

for p in $PROGRAMS; do
    $SUDO install -D -m 0755 "$bindir/$p" "$DESTDIR$PREFIX/bin/$p"
done
$SUDO install -D -m 0644 "$stage/ri3.desktop" "$DESTDIR$SESSION"
$SUDO install -D -m 0644 crates/ri3-tool/data/ri3-portals.conf "$DESTDIR$PORTALS"
$SUDO install -D -m 0644 "$stage/ri3-tool.bash" "$DESTDIR$BASH_COMPLETION"
$SUDO install -D -m 0644 "$stage/_ri3-tool" "$DESTDIR$ZSH_COMPLETION"
$SUDO install -D -m 0644 "$stage/ri3-tool.fish" "$DESTDIR$FISH_COMPLETION"
$SUDO install -D -m 0644 readme.md "$DESTDIR$DOC/readme.md"
$SUDO install -D -m 0644 debian/copyright "$DESTDIR$DOC/copyright"
# PAM reads only /etc/pam.d; an existing file is the admin's and stays.
if [ ! -e "$DESTDIR$PAM" ]; then
    $SUDO install -D -m 0644 crates/ri3-lock/pam.d/ri3-lock "$DESTDIR$PAM"
fi
echo "Installed ri3 to $DESTDIR$PREFIX. Next: ri3-tool init"
