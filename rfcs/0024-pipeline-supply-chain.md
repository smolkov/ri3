# Harden the pipelines against malicious dependencies

- RFC: 0024
- Status: accepted
- Spec: [security](../spec/security.md); changes
  [installation](../spec/installation.md) (Release)

## Summary

Make it hard for a malicious crate or GitHub action to get into `ri3`,
and limit what one can do when it does. Dependencies are checked by
`ci/audit.sh`; the pipelines use only GitHub's own actions, pinned to a
commit; code of dependencies never runs in a job that can write to the
repository; and a release can be verified by who installs it.

## Motivation

`ri3` locks the screen, checks the password and sees all input. Its
build runs code of strangers: the lock file has 541 packages, 93 with a
build script and 35 proc macros, and each runs while `cargo` builds. In
August 2026 a stolen account
[published malicious versions](https://blog.rust-lang.org/2026/08/20/supply-chain-attack-on-arrayref/)
of `arrayref`, which ran in a build script. `ri3` depends on
`arrayref`; its lock file holds 0.3.9, which is not one of them.

A check of the repository on 2026-12-10 found:

| Finding | Risk |
|---------|------|
| `release.yml` gives `contents: write` to all its jobs, and `checkout` leaves the token in `.git/config`. | **High.** A build script or a test of any dependency can push to `main` and replace releases. |
| All actions are named by a tag or branch; three are from third parties, and all three run in the jobs that build or publish the package. | **High.** Who takes over such a tag runs code in the release with the write token. |
| `ci/audit.sh`, `deny.toml` and `spec/security.md`, which `AGENTS.md` names, do not exist. | **High.** Nothing looks for known bad or vulnerable crates. |
| `serde_json` 1.0.154 has three advisories (RUSTSEC-2026-0649, -0650, -0659); -0650 overflows the stack on untrusted input. Fixed in 1.0.157. | **High.** A crash, see "Never crash" in `AGENTS.md`. |
| `ci/check.sh` and `ci/test.sh` run `cargo` without `--locked`. | Medium. CI may build versions that are not in `Cargo.lock`. |
| `main` and the `v*` tags are not protected; releases can be changed later. | Medium. |
| The `.deb` has only a `SHA256SUMS` next to it. | Medium. Who replaces one replaces both. |
| Dependabot alerts are off. | Medium. |
| `serde`, `serde_core` and `serde_derive` 1.0.229 are yanked; seven crates are unmaintained. | Low. |

In order already: all crates are from crates.io with a checksum, the
default token of a workflow is read-only, pull requests get no secrets,
there is no cache to poison, and secret scanning is on.

## Scope

In: the two workflows, the `ci/` scripts, `deny.toml`, Dependabot, the
settings of the GitHub repository, verifying a release.

Out: reviewing the source of all dependencies (`cargo-vet`); fewer
dependencies; reproducible builds; signing with a key of our own; the
developer's machine, where build scripts run as the user.

## Guide-level explanation

Who installs `ri3` can check that the package was built by this
repository's release workflow:

```sh
gh attestation verify ri3_0.2.0-1_amd64.deb --repo smolkov/ri3 \
  --signer-workflow smolkov/ri3/.github/workflows/release.yml
```

Who changes a dependency runs `ci/audit.sh`. A new crate with a build
script stops it:

```
error[build-script-not-allowed]: crate 'foo = 1.2.0' has a build script
```

Read the script; if it is fine, add the crate to `deny.toml`.

## Reference-level explanation

All of this is **(proposal)**.

**Audit.** `ci/audit.sh` runs `cargo deny --locked check`. `deny.toml`:

- `[graph]`: only `x86_64-unknown-linux-gnu`, what is built.
- `[advisories]`: a vulnerability or a yanked crate is an error;
  unmaintained is one for direct dependencies only. An exception is an
  `ignore` entry with its reason and the date to look again.
- `[licenses]`: a list of the licences in use; others are an error.
- `[sources]`: only crates.io; no git, no other registry.
- `[bans]`: no wildcard versions; duplicates are allowed.
  `[bans.build]`: `allow-build-scripts` lists the crates that may have a
  build script. It does not cover proc macros; `cargo-deny` cannot.

`spec/security.md`, "Dependency advisories", says how a finding is
handled: update; else replace; else ignore with a reason.

**New versions wait.** A bad version is mostly found within days, so one
is taken only when seven days old: in Dependabot (`cooldown`) and in
`.cargo/config.toml` (`registry.global-min-publish-age`, from Cargo
1.100; check there that it is stable). Security updates do not wait.

**Dependabot.** Weekly pull requests for `cargo` and `github-actions`,
grouped. Never merged automatically. Alerts are on.

**Actions.** Only those of GitHub itself, each by its full commit SHA
with the version as a comment. The third-party ones go:

| Now | Then |
|-----|------|
| `dtolnay/rust-toolchain` | `rustup`: on the runner already, in the container from Debian |
| `taiki-e/install-action` | `cargo install --locked cargo-deb@<version>` |
| `softprops/action-gh-release` | `gh release create`, on the runner already |

`cargo-deny` and `zizmor` are downloaded at a fixed version and compared
with a SHA-256 kept in `ci/`.

**Jobs.** `permissions: {}` at the top of each workflow, and for each
job only what it needs; `persist-credentials: false` at each `checkout`.

| Job | Runs code of dependencies | Permissions |
|-----|---------------------------|-------------|
| `check`, `package`, `test` | yes | `contents: read` |
| `audit` | no | `contents: read` |
| `publish` | no | `contents: write`, `id-token: write`, `attestations: write` |

- `publish` does not check out or build anything. `package` hands it
  the SHA-256 of the `.deb` as a job output, and it stops when the file
  differs. It attests the file, then creates the release.
- `package` downloads first (`cargo fetch --locked`), then builds in a
  container without network, so a build script cannot load more code or
  send anything away. It can still change the package it builds; the
  audit and the wait are what stands against that.
- `release.yml` needs `audit` too. `ci.yml` runs on pushes to `main`, on
  pull requests and, for `audit`, once a week.
- `ci/check.sh` and `ci/test.sh` pass `--locked` to `cargo`.

**Workflow check.** `audit` also runs `zizmor` on `.github/`, with its
online checks: it finds unpinned actions, too wide permissions,
injection from `${{ }}`, and a pinned SHA that is only in a fork of the
action.

**Repository settings.** Made by the owner, by hand, listed in
`spec/security.md`:

- Actions: only GitHub's own; a full SHA is required.
- Pull requests from outside: each needs approval to run.
- `main`: no force push, no deletion. Tags `v*`: no change, no deletion.
- Releases are immutable.
- The `release` environment, which `publish` uses: the owner approves.

## Dependencies

No crates. In the pipelines: `cargo-deny`, `zizmor`.

## Testing

- `ci/audit.sh` passes; it fails with `serde_json` 1.0.154, and with a
  crate taken out of `allow-build-scripts`.
- `zizmor` finds nothing.
- A release, with a test tag if wanted: `gh attestation verify` accepts
  the package and rejects one with a byte changed.

## Implementation plan

1. **Close the write token**
   - Status: done; the tests that need GitHub are still to run
   - Files: `.github/workflows/*.yml`, `ci/check.sh`, `ci/test.sh`
   - Result: permissions per job, no kept credentials, pinned actions
     and no third-party ones, `--locked`.
   - Tests: CI on `main`.
2. **Audit**
   - Status: done
   - Files: `ci/audit.sh`, `deny.toml`, `Cargo.lock`,
     `spec/security.md`, `ci.yml`, `release.yml`, `todo.md`
   - Result: `serde_json` and `serde` updated; `cargo-deny` and `zizmor`
     run in CI.
   - Tests: as above.
3. **Updates that wait**
   - Status: done; the tests that need GitHub are still to run
   - Files: `.github/dependabot.yml`, `.cargo/config.toml`
   - Result: grouped pull requests of versions seven days old.
   - Tests: the first Dependabot run.
4. **Release that can be verified**
   - Status: done; the tests that need GitHub are still to run
   - Files: `release.yml`, `ci/package.sh`, `spec/installation.md`,
     `readme.md`
   - Result: build without network, SHA-256 handed over, attestation.
   - Tests: the next release.
5. **Repository settings**
   - Status: todo
   - Files: `spec/security.md`
   - Result: set by the owner, after step 1, or CI stops working.
   - Tests: a run of CI with the settings on.

## Decisions

Accepted on 2026-12-10, with both questions answered as proposed:

1. **Pull requests for `main`?** No, pushing to `main` stays possible, as
   it is done now. Requiring them with a passing CI would also stop a
   stolen token from pushing, but slows down one developer.
2. **Approve each release?** Yes, one click on GitHub after the tag is
   pushed.

Found while building:

- `serde` went back to 1.0.228, as 1.0.230 was two days old.
- `chrono`, a direct dependency, is unmaintained (RUSTSEC-2026-0543):
  ignored until 2027-03-10.
- `cargo-deb` is built without network too, so it is downloaded as a
  source of a fixed SHA-256 instead of by `cargo install`.
- `wildcards = "deny"` accepts dependencies by path only in crates with
  `publish = false`; all crates of the workspace have it now.
- CI on `main` failed before: a test committed without a git identity.
