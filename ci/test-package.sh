#!/bin/sh
# Installs a built package on a clean Debian, checks that it works, and
# that purging it leaves none of its files. Runs as root in a throw-away
# debian:trixie container, as the release workflow does:
#
#   podman run --rm -v "$PWD:/src:ro" -w /src debian:trixie \
#       ci/test-package.sh target/debian/ri3_<version>-1_amd64.deb
#
# Also runs lintian: errors fail, warnings are listed.
set -eu

deb=${1:?usage: test-package.sh <ri3_*.deb>}
[ "$(id -u)" = 0 ] || { echo "test-package.sh: runs as root in a container" >&2; exit 2; }
version=$(dpkg-deb -f "$deb" Version | sed 's/-[^-]*$//')

export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get install -y -q lintian
lintian --fail-on error --tag-display-limit 0 "$deb"

cp "$deb" /tmp/ri3.deb
apt-get install -y -q /tmp/ri3.deb
files=$(dpkg -L ri3 | while read -r f; do [ -d "$f" ] || echo "$f"; done)

ri3 --version | grep -qx "ri3 $version"
ri3-tool --version | grep -qx "ri3-tool $version"

# ri3-tool does not run as root: as a new user. Exit code 3 is a `fail`.
useradd -m tester
su tester -c 'ri3-tool doctor programs session pam portals'

apt-get purge -y -q ri3
left=0
for f in $files; do
    if [ -e "$f" ]; then
        echo "test-package.sh: $f is left after purge" >&2
        left=1
    fi
done
[ "$left" = 0 ]
echo "test-package.sh: $deb installs, works and purges cleanly"
