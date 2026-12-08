# Installation and a Debian package

- RFC: 0012
- Status: done
- Spec: new `spec/installation.md`; changes
  [tool](../spec/tool.md) (`init` steps, [System files](../spec/tool.md#system-files),
  `doctor` checks `programs`, `session`, `portals`)

## Summary

Say in one place how `ri3` is installed, and build a Debian package,
`ri3_<version>-1_<arch>.deb`, that installs all `ri3` programs, the
session file, the PAM file, the portal config and the shell completion
of `ri3-tool`. A git tag `v<version>` builds the package in CI and
attaches it to the GitHub release. `ri3-tool` learns that a package
installed these files and no longer writes its own copies.

## Motivation

- Today `ri3` is installed with one `cargo install` per crate (seven
  programs), plus `ri3-tool init` for the files outside `$HOME`. That
  needs a Rust toolchain and the `-dev` libraries, and takes a long
  build on every machine.
- A display manager needs the session file under `/usr/share`, and the
  programs at a path every user can run; `~/.cargo/bin` is neither.
- The `programs` check of `doctor` fails when the seven programs are of
  different versions. One package installs them together.
- Removing `ri3` should remove everything it installed, which `dpkg`
  does and a set of `cargo install` calls does not.

## Scope

In: the spec of installation (from the package, from source); one
binary package built with `cargo-deb`; the release workflow that builds
it; the changes in `ri3-tool` for a packaged install; the readme.

Out: a Debian source package for the archive (`dh-cargo` needs every
crate packaged in Debian, and `iced` and `smithay` are not, at these
versions); an apt repository; man pages; packages for other
distributions (RPM, Arch).

## Guide-level explanation

```sh
sudo apt install ./ri3_0.1.0-1_amd64.deb   # from the GitHub release page
ri3-tool init                            # config, default session, backup
```

`init` then writes no system files and does not ask for `sudo`: the
package installed them. GDM, SDDM and LightDM list "ri3" at once.
`sudo apt remove ri3` removes the programs and those files; `purge`
also removes `/etc/pam.d/ri3-lock`. The user's config stays.

From source, for development:

```sh
sudo apt install libseat-dev libinput-dev libudev-dev libgbm-dev \
  libxkbcommon-dev libpam0g-dev libpulse-dev pkg-config
ci/install.sh            # builds and installs to /usr/local, asks for sudo
```

A release: set the version in `Cargo.toml`, tag `v0.1.0`, push the tag.
CI builds the package and attaches it to the release.

## Reference-level explanation

**Package contents.** One package, `ri3`. **(proposal)**

| Path | From |
|------|------|
| `/usr/bin/ri3`, `ri3msg`, `ri3-status`, `ri3-run`, `ri3-lock`, `ri3-settings`, `ri3-tool` | `cargo build --release --workspace` |
| `/usr/share/wayland-sessions/ri3.desktop` | `crates/ri3-tool/data/ri3.desktop`, `Exec=/usr/bin/ri3` |
| `/etc/pam.d/ri3-lock` (conffile) | `crates/ri3-lock/pam.d/ri3-lock` |
| `/usr/share/xdg-desktop-portal/ri3-portals.conf` | `crates/ri3-tool/data/ri3-portals.conf` |
| `/usr/share/bash-completion/completions/ri3-tool`, `/usr/share/zsh/vendor-completions/_ri3-tool`, `/usr/share/fish/vendor_completions.d/ri3-tool.fish` | `ri3-tool completions <shell>` run at build time |
| `/usr/share/doc/ri3/` | `readme.md`, `copyright` (MIT) |

The `.desktop`, PAM and portal files are the same files `ri3-tool`
builds in, so the package and `init` can never write different content.

**Dependencies.**
- `Depends`: what the programs link, from `dpkg-shlibdeps`
  (`libseat1`, `libinput10`, `libudev1`, `libgbm1`, `libxkbcommon0`,
  `libpam0g`, `libpulse0`, …), plus `libegl1`, `libgles2` and
  `libegl-mesa0 | libegl-vendor`, which are loaded at run time and so
  not seen by `dpkg-shlibdeps`.
- `Recommends`: `xwayland`, `xdg-desktop-portal-wlr`,
  `xdg-desktop-portal-gtk`, `pipewire-pulse | pulseaudio`, `git`,
  `foot | x-terminal-emulator`. **(proposal)**
- `Suggests`: `network-manager`, `bluez`.

**No maintainer scripts.** The package installs files only. It does
not set the user's session: that is per user, and `ri3-tool init`
does it. **(proposal)**

**Build.** `ci/package.sh`: `cargo build --release --workspace
--locked`, generate the completion scripts, then `cargo deb -p ri3-wm
--no-build`. The `[package.metadata.deb]` section of
`crates/ri3-wm/Cargo.toml` lists the assets above. Built on Debian 13
(trixie) in a container, for `amd64` **(proposal)**; a package built on
a newer system does not install on an older one (glibc), so each
supported release gets its own build.

**Version.** The workspace version, now `0.1.0`, package revision
`-1`: `ri3_0.1.0-1_amd64.deb`. `ri3 --version` and `ri3-tool --version` print
the same.

**Release workflow.** `.github/workflows/release.yml`, on a tag
`v*`: checks that the tag equals the workspace version, runs
`ci/check.sh` and `ci/test.sh`, runs `ci/package.sh`, runs `lintian`
(errors fail the build, warnings are listed), and attaches the `.deb`
and its `SHA256SUMS` to the GitHub release.

**From source.** `ci/install.sh` builds the release and installs the
same files under `/usr/local` (`/usr/local/bin`,
`/usr/local/share/wayland-sessions`, …), through `sudo install`. It is
what `cargo install` cannot do: put the session file where display
managers look. `ci/install.sh --uninstall` removes them.

**Changes in `ri3-tool`.**
- `init` step 2 skips the portal config and the completion when the
  package's files exist; step 3 already skips the session file when
  `/usr/share/wayland-sessions/ri3.desktop` exists, and does the same
  for the PAM file when `/etc/pam.d/ri3-lock` exists.
- `doctor session` warns when both `/usr/share/…/ri3.desktop` and
  `/usr/local/share/…/ri3.desktop` exist: the login screen lists ri3
  twice. The fix removes the `/usr/local` one (`sudo rm`), after
  asking.
- `doctor programs` names `sudo apt install ./ri3_<version>-1_<arch>.deb`
  as the fix when `dpkg` owns `/usr/bin/ri3`, else `ci/install.sh`.
- `doctor portals` accepts `/usr/share/xdg-desktop-portal/ri3-portals.conf`.

## Dependencies

`cargo-deb` as a build tool only (not a crate dependency). `lintian` in
the release workflow.

## Testing

- **Package:** in CI, the built `.deb` is installed in a clean
  `debian:trixie` container with `apt install ./ri3_*.deb`; then
  `ri3 --version`, `ri3-tool --version` and
  `ri3-tool doctor programs session pam portals` must pass, and
  `apt purge ri3` must leave no file of the package.
- **Contents:** `dpkg-deb -c` against the table above, so a missing
  asset fails the build.
- **`ri3-tool`:** doctor and init tests in a temp root with the package
  files present: nothing written, no `sudo` recorded; the duplicate
  session file found.
- **Manual:** install on a trixie machine with GDM, log in to ri3, lock
  the screen, share the screen in a browser; listed in `todo.md`.

## Implementation plan

1. **Spec and from-source install**
   - Status: done
   - Files: `spec/installation.md` (new), `spec/readme.md`,
     `ci/install.sh` (new), `readme.md`
   - Result: one command installs `ri3` from source for all users.
   - Tests: `ci/install.sh` into a temp `DESTDIR`, its file list checked.
2. **Package**
   - Status: done
   - Files: `crates/ri3-wm/Cargo.toml` (`[package.metadata.deb]`),
     `ci/package.sh` (new), `debian/copyright` (new)
   - Result: `ci/package.sh` builds a `.deb` that installs and works.
   - Tests: contents and install tests.
3. **`ri3-tool` with a packaged install**
   - Status: done
   - Files: `ri3-tool` `system`, `init`, `doctor/install.rs`,
     `spec/tool.md`
   - Result: `init` writes no system files over a package; `doctor`
     finds a duplicate session file.
   - Tests: `ri3-tool` tests above.
4. **Release workflow**
   - Status: done; not yet run on a tag
   - Files: `.github/workflows/release.yml` (new), `.github/workflows/ci.yml`
     (the missing `libpam0g-dev` and `libpulse-dev`), `readme.md`
     (release process)
   - Result: a tag builds, tests and publishes the package.
   - Tests: the workflow run on a test tag.

## Open questions

Answered by the user on 2026-12-08:

1. **Distributions:** Debian 13 (trixie) only, for now.
2. **Architectures:** `amd64` only, for now.
3. **One package or several:** one `ri3` package with all programs.
4. **Maintainer:** Aleksandr Smolkov <sascha.smolkov@gmail.com>.
5. **An apt repository:** later; out of scope (see Scope).

## Notes from the implementation

- `ci/check.sh` and `ci/test.sh`, which `AGENTS.md` and the release
  workflow name, did not exist; they were added, and `ci/test.sh` also
  runs `ci/test-install.sh`. The install test of the package is
  `ci/test-package.sh`, run by the workflow in a clean container.
- The completion scripts are made with `COMPLETE=<shell> ri3-tool`
  (the same script `completions <shell>` prints), as `ri3-tool` does
  not run as root and the build container runs as root.
- `cargo-deb` takes the package summary from the crate description, so
  `ri3-wm`'s description became the package's summary line.
- The release workflow runs `ci/check.sh` and `ci/test.sh` in their own
  job on the runner, not in the container: the container runs as root,
  and the tests run `ri3-tool`, which refuses root. The first run on
  `v0.1.0` failed so; the workflow also lacked `libclang-dev`.
- `lintian` gives no errors; warnings: no man pages (out of scope) and
  `initial-upload-closes-no-bugs`.
