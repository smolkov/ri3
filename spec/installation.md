# Installation

Part of the [ri3 specification](readme.md). Choices not yet agreed are
marked **(proposal)**.

Built by [RFC 0012](../rfcs/0012-installation-debian-package.md).

How `ri3` gets onto a machine: from the Debian package, or from source
for all users. Both install the same files; then
[`ri3-tool init`](tool.md#init) sets up the user.

## Goals and limits

- **All programs together.** The seven programs (`ri3`, `ri3msg`,
  `ri3-status`, `ri3-run`, `ri3-lock`, `ri3-settings`, `ri3-tool`) are
  always installed at the same version, as `doctor programs` expects.
- **For every user.** The programs are at a path every user and the
  display manager can run; the session file is where display managers
  look.
- **Removable.** Removing `ri3` removes everything it installed. The
  user's config under `$HOME` stays.
- **No Rust needed** to install the package.
- Out: a Debian source package for the archive, an apt repository, man
  pages, packages for other distributions.

## Files

| Path (package) | Path (from source) | Content |
|----------------|--------------------|---------|
| `/usr/bin/<program>` | `/usr/local/bin/<program>` | The seven programs, release build. |
| `/usr/share/wayland-sessions/ri3.desktop` | `/usr/local/share/wayland-sessions/ri3.desktop` | `crates/ri3-tool/data/ri3.desktop` with `Exec=` the path of `ri3`. |
| `/etc/pam.d/ri3-lock` | `/etc/pam.d/ri3-lock` | `crates/ri3-lock/pam.d/ri3-lock`. |
| `/usr/share/xdg-desktop-portal/ri3-portals.conf` | `/usr/local/share/xdg-desktop-portal/ri3-portals.conf` | `crates/ri3-tool/data/ri3-portals.conf`. |
| `/usr/share/bash-completion/completions/ri3-tool` | `/usr/local/share/bash-completion/completions/ri3-tool` | What `COMPLETE=bash ri3-tool` prints, made at build time. |
| `/usr/share/zsh/vendor-completions/_ri3-tool` | `/usr/local/share/zsh/site-functions/_ri3-tool` | The same for zsh. |
| `/usr/share/fish/vendor_completions.d/ri3-tool.fish` | `/usr/local/share/fish/vendor_completions.d/ri3-tool.fish` | The same for fish. |
| `/usr/share/doc/ri3/` | `/usr/local/share/doc/ri3/` | `readme.md`, `copyright` (MIT, `debian/copyright`); the package also `changelog.Debian.gz`. |

- The session, PAM and portal files are the files `ri3-tool` builds
  in, so a package, `ci/install.sh` and `init` never write different
  content.
- `ri3-tool` knows these paths: `init` writes no copy of a file a
  package or `ci/install.sh` installed, and `doctor` accepts them; see
  [tool](tool.md#system-files).

## Debian package

One binary package, `ri3`, file `ri3_<version>-1_<arch>.deb`.

- **Built** by `ci/package.sh` with `cargo-deb`: `cargo build --release
  --workspace --locked`, the session file and completion scripts into
  `target/deb-assets/`, then `cargo deb -p ri3-wm --no-build`. The
  `[package.metadata.deb]` section of `crates/ri3-wm/Cargo.toml` lists
  the files. The script checks the package's file list against the
  table above and fails on any difference, and writes `SHA256SUMS`.
- **Where.** Debian 13 (trixie), `amd64`. A package built on a newer
  system does not install on an older one (glibc), so each supported
  release would get its own build.
- **Version.** The workspace version, revision `1`. `ri3 --version` and
  `ri3-tool --version` print the version. The `changelog.Debian.gz` is
  made by `ci/package.sh` from the version and the date of the commit.
- **Maintainer:** Aleksandr Smolkov <sascha.smolkov@gmail.com>.
- **Depends:** the libraries the programs link, from `dpkg-shlibdeps`,
  plus `libegl1`, `libgles2` and `libegl-mesa0 | libegl-vendor`, which
  are loaded at run time.
- **Recommends:** `xwayland`, `xdg-desktop-portal-wlr`,
  `xdg-desktop-portal-gtk`, `pipewire-pulse | pulseaudio`, `git`,
  `foot | x-terminal-emulator`. **Suggests:** `network-manager`,
  `bluez`.
- **No maintainer scripts.** The package installs files only. Setting
  the user's session is per user and done by `ri3-tool init`. A user
  without a config gets the default one when `ri3` first starts
  ([first start](configuration.md#first-start)).
- `/etc/pam.d/ri3-lock` is a conffile: an edited one survives an
  upgrade; `apt purge` removes it.
- **Checked** by `ci/test-package.sh`, in a clean `debian:trixie`
  container: `lintian` (errors fail, warnings are listed), `apt install`
  of the package, `ri3 --version` and `ri3-tool --version`,
  `ri3-tool doctor programs session pam portals` as a user, and
  `apt purge` leaving no file of the package.

```sh
sudo apt install ./ri3_0.1.0-1_amd64.deb
ri3-tool init
```

## From source

`ci/install.sh` builds the release and installs the files of the
table under `$PREFIX` (default `/usr/local`), with `sudo install`. It
is what `cargo install` cannot do: put the session file where display
managers look, and all programs at once.

- `--uninstall` removes them again.
- `--no-build` and `--bin-dir <dir>` install binaries built already.
- `DESTDIR=<dir>` installs below `<dir>` without `sudo`; the tests use
  it (`ci/test-install.sh`).
- `/etc/pam.d/ri3-lock` is installed only when missing, and
  `--uninstall` removes it only when unchanged.
- The build needs Rust and the `-dev` libraries: `libseat-dev
  libinput-dev libudev-dev libgbm-dev libxkbcommon-dev libpam0g-dev
  libpulse-dev libclang-dev pkg-config` on Debian (`libclang` for
  bindgen).

## Release

1. Set the version in `[workspace.package]` of `Cargo.toml`.
2. Tag `v<version>` and push the tag.
3. `.github/workflows/release.yml` runs `ci/audit.sh`, and
   `ci/check.sh` and `ci/test.sh` as a user, as `ci.yml` does
   (`ri3-tool` does not run as root, and a container job runs as root);
   checks that the tag is the workspace version; builds the package with
   `ci/package-container.sh`, which runs `ci/package.sh` in a
   `debian:trixie` container without network; and runs
   `ci/test-package.sh` in a clean one.
4. Approve the job `publish` on GitHub. It attests the `.deb` and
   attaches it and `SHA256SUMS` to the GitHub release of the tag.

What each job may do: [security](security.md#pipelines).

## Verifying a release

Each package has an attestation, signed by GitHub, that this
repository's release workflow built it. It is checked with the GitHub
CLI:

```sh
gh attestation verify ri3_<version>-1_amd64.deb --repo smolkov/ri3 \
  --signer-workflow smolkov/ri3/.github/workflows/release.yml
```

`SHA256SUMS` only finds a broken download: who can replace the package
can replace it too.
