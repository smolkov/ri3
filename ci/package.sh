#!/bin/sh
# Builds the Debian package ri3_<version>-1_<arch>.deb into target/debian/
# and checks its contents. See spec/installation.md.
#
#   ci/package.sh             build the release, then the package
#   ci/package.sh --no-build  package the binaries in target/release/
#
# Needs cargo-deb and dpkg-dev (dpkg-shlibdeps).
set -eu

cd "$(dirname "$0")/.."

build=1
for a in "$@"; do
    case $a in
    --no-build) build=0 ;;
    -h | --help)
        sed -n '2,8s/^# \{0,1\}//p' "$0"
        exit 0
        ;;
    *)
        echo "package.sh: unknown argument $a" >&2
        exit 2
        ;;
    esac
done

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
maintainer=$(sed -n 's/^maintainer = "\(.*\)"/\1/p' crates/ri3-wm/Cargo.toml)
[ -n "$version" ] || { echo "package.sh: no version in Cargo.toml" >&2; exit 1; }

if [ "$build" = 1 ]; then
    cargo build --release --workspace --locked
fi

# The files made at build time, as the [package.metadata.deb] assets name them.
assets=target/deb-assets
rm -rf "$assets"
mkdir -p "$assets"
sed 's|^Exec=.*|Exec=/usr/bin/ri3|' crates/ri3-tool/data/ri3.desktop >"$assets/ri3.desktop"
# The registration script, as `ri3-tool completions <shell>` prints it;
# this form also runs as root, in a build container.
COMPLETE=bash target/release/ri3-tool >"$assets/ri3-tool.bash"
COMPLETE=zsh target/release/ri3-tool >"$assets/_ri3-tool"
COMPLETE=fish target/release/ri3-tool >"$assets/ri3-tool.fish"
# The date of the commit, so the same commit builds the same changelog.
date=$(git log -1 --format=%cD 2>/dev/null || date -R)
cat >"$assets/changelog" <<EOF
ri3 ($version-1) unstable; urgency=medium

  * Release $version. See https://github.com/smolkov/ri3/releases.

 -- $maintainer  $date
EOF

mkdir -p target/debian
arch=$(dpkg --print-architecture)
deb=target/debian/ri3_${version}-1_${arch}.deb
rm -f "$deb"
cargo deb -p ri3-wm --no-build --locked -o "$deb"

# The contents, against the table in spec/installation.md.
expected='./etc/pam.d/ri3-lock
./usr/bin/ri3
./usr/bin/ri3-lock
./usr/bin/ri3-run
./usr/bin/ri3-settings
./usr/bin/ri3-status
./usr/bin/ri3-tool
./usr/bin/ri3msg
./usr/share/bash-completion/completions/ri3-tool
./usr/share/doc/ri3/changelog.Debian.gz
./usr/share/doc/ri3/copyright
./usr/share/doc/ri3/readme.md
./usr/share/fish/vendor_completions.d/ri3-tool.fish
./usr/share/wayland-sessions/ri3.desktop
./usr/share/xdg-desktop-portal/ri3-portals.conf
./usr/share/zsh/vendor-completions/_ri3-tool'
actual=$(dpkg-deb -c "$deb" | awk '$1 !~ /^d/ { print $6 }' | LC_ALL=C sort)
if [ "$actual" != "$expected" ]; then
    echo "package.sh: $deb holds other files than expected:" >&2
    printf '%s\n' "$expected" >"$assets/expected"
    printf '%s\n' "$actual" >"$assets/actual"
    diff -u "$assets/expected" "$assets/actual" >&2 || true
    exit 1
fi
dpkg-deb -x "$deb" "$assets/root"
grep -qx 'Exec=/usr/bin/ri3' "$assets/root/usr/share/wayland-sessions/ri3.desktop"
dpkg-deb -I "$deb" conffiles 2>/dev/null | grep -qx '/etc/pam.d/ri3-lock' || {
    echo "package.sh: /etc/pam.d/ri3-lock is not a conffile" >&2
    exit 1
}

(cd target/debian && sha256sum "$(basename "$deb")" >SHA256SUMS)
echo "$deb"
