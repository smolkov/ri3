# Security of the supply chain

Part of the [ri3 specification](readme.md).

Built by [RFC 0024](../rfcs/0024-pipeline-supply-chain.md).

How a malicious crate or GitHub action is kept out of `ri3`, and how
little one can do that gets in. `ri3` locks the screen, checks the
password and sees all input, and its build runs the build scripts and
proc macros of its dependencies.

Out: reviewing the source of all dependencies, reproducible builds,
signing with a key of our own, and the developer's machine, where build
scripts run as the user.

## Audit

`ci/audit.sh` runs in CI on each push to `main`, each pull request, each
release and once a week. Run it when `Cargo.lock`, `deny.toml` or
`.github/` changes. It downloads its tools at the version and SHA-256 in
`ci/tools.txt`, with `ci/fetch-tool.sh`, into `target/ci-tools/`, and
runs:

- **`cargo-deny`**, whose rules are in `deny.toml`, for
  `x86_64-unknown-linux-gnu`, what is built:

  | Check | An error |
  |-------|----------|
  | Advisories | A vulnerability; a yanked version; an unmaintained direct dependency. |
  | Licences | One that is not in the list. |
  | Sources | Anything but crates.io and `vendor/`. |
  | Bans | A wildcard version; a build script of a crate that is not in `allow-build-scripts`. |

- **`zizmor`** on `.github/`: unpinned actions, too wide permissions,
  injection from `${{ }}`. Its online checks, such as a pinned SHA that is
  only in a fork of the action, need `$GH_TOKEN`; CI sets it.

## Dependency advisories

A finding is handled by the first of these that is possible:

1. **Update** to a version without it.
2. **Replace** the crate.
3. **Ignore** it: an entry in `ignore` of `deny.toml` with the reason,
   and as `expiry` the date to look again. From that date it is an error
   again. Only when it does not affect `ri3`, or while 1 and 2 are not
   yet possible; the latter also gets a line in `todo.md`.

## Vendored crates

A crate that needs a fix no release has is kept in `vendor/`, and
`[patch.crates-io]` in `Cargo.toml` makes the build use it; a git version
is not allowed. It is the release from crates.io without its own
`Cargo.lock`, `Cargo.toml.orig` and dot files of its repository, with
`vendor/<crate>.patch` applied, which is all that differs.

Advisories are not matched to a vendored crate: check for them by hand.
Dependabot does not update it. Remove it once a release has the fix.

| Crate | Why | Until |
|-------|-----|-------|
| `smithay` 0.7.0 | Only the first paste from a Wayland program into one X11 window worked (VirtualBox): finished transfers were kept and refused at the next request. | The release after 0.7.0; `master` has the fix. |

## Build scripts

A new crate with a build script fails the audit. Read the script; if it
is fine, add the crate to `allow-build-scripts`. The crates there on
2026-12-10 were taken as they were, without reading them.

The list is by name: a new version of a crate in it is not noticed. Proc
macros run too, but `cargo-deny` does not check them.

## New versions wait

A bad version is mostly found within days, so one is taken only when
seven days old: `cooldown` in `.github/dependabot.yml`, and
`registry.global-min-publish-age` in `.cargo/config.toml`, which Cargo
before 1.100 ignores with a warning. The tools in `ci/tools.txt` wait too.

Security updates do not wait. By hand:

```sh
CARGO_REGISTRY_GLOBAL_MIN_PUBLISH_AGE=0 cargo update -p <crate> --precise <version>
```

Dependabot opens grouped pull requests every week, for crates and for
actions. They are never merged automatically.

## Pipelines

- **Actions:** only GitHub's own, each by its full commit SHA with the
  version as a comment.
- **Permissions:** none for a workflow; each job has what it needs. Each
  `checkout` has `persist-credentials: false`.
- **`--locked`:** `cargo` builds the versions in `Cargo.lock`.

| Job | Runs code of dependencies | Permissions |
|-----|---------------------------|-------------|
| `check`, `package`, `test` | yes | `contents: read` |
| `audit` | no | `contents: read` |
| `publish` | no | `contents: write`, `id-token: write`, `attestations: write` |

- **`package`** runs `ci/package-container.sh`: the image
  (`ci/package.Dockerfile`) downloads the crates and the source of
  `cargo-deb`, and the build runs in it without network. The sources are
  copied in and only the package comes out, so a build script can neither
  load more code, nor send anything away, nor change what the job runs
  afterwards. It can still change the package it builds; the audit and
  the wait stand against that.
- **`publish`** checks out and builds nothing. It stops when the SHA-256
  of the `.deb` is not the one `package` handed over as a job output. It
  attests the package, then creates the release. How to verify one:
  [Installation](installation.md#verifying-a-release).

## Repository settings

Set by the owner on GitHub, by hand, once the workflows with pinned
actions are on `main`; CI stops working otherwise.

| Where | Setting |
|-------|---------|
| Actions, General | Only actions created by GitHub; a full-length commit SHA is required. |
| Actions, General | Pull requests from outside: approval for all external contributors. |
| Rules, branch `main` | No force push, no deletion. Pushing stays possible without a pull request. |
| Rules, tags `v*` | No update, no deletion. |
| General, Releases | Releases are immutable. |
| Environments, `release` | The owner is a required reviewer, so approves each release; only tags `v*`. |
| Advanced Security | Dependabot alerts and security updates are on. |
