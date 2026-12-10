# ri3 RFCs process

An RFC (request for comments) proposes a change to `ri3` before it is
built: a new feature, a milestone, or a decision the spec leaves open. It
gives one place to agree on the direction, so the work that follows is
predictable for everyone involved.

## RFCs

| RFC | Title | Status |
|-----|-------|--------|
| [0001](0001-first-implementation.md) | First implementation | done |
| [0002](0002-status-bar.md) | Status bar | done |
| [0003](0003-quick-panels.md) | Quick panels | done |
| [0004](0004-application-runner.md) | Application runner | done |
| [0005](0005-command-panel.md) | Command panel | done |
| [0006](0006-lock-screen.md) | Lock screen | done |
| [0007](0007-outputs-and-input.md) | Outputs and input devices | done |
| [0008](0008-settings-window.md) | Settings window | done |
| [0009](0009-wifi-bluetooth-sound-settings.md) | Wi-Fi, Bluetooth and Sound settings | done |
| [0010](0010-themes.md) | Themes | done |
| [0011](0011-ri3-tool.md) | ri3-tool: setup, import, backup, sync, doctor | done |
| [0012](0012-installation-debian-package.md) | Installation and a Debian package | done |
| [0013](0013-notices-and-dialogs.md) | Notices and dialogs | done |
| [0014](0014-backup-packages-add-remove.md) | Packages in the backup, add and remove | done |
| [0015](0015-window-management-improvements.md) | Window management improvements | done |
| [0016](0016-workspace-settings.md) | Workspace settings and labels in the bar | done |
| [0017](0017-focus-border-and-mouse-warping.md) | Softer focus border and mouse warping | done |
| [0018](0018-xwayland-and-client-fullscreen.md) | Xwayland, a shared clipboard and client fullscreen | done |
| [0019](0019-wired-network-in-bar-and-panel.md) | Wired network in the bar and the Wi-Fi panel | done |
| [0020](0020-network-date-time-notifications-pages.md) | Network, Date and time, and Notifications pages | draft |
| [0021](0021-backup-config-file.md) | A config file of its own for backups | done |
| [0022](0022-screenshots.md) | Screenshots | done |
| [0023](0023-backup-list.md) | List the files and packages in the backup | done |
| [0024](0024-pipeline-supply-chain.md) | Harden the pipelines against malicious dependencies | accepted |



## Place among the project files

| File | Says |
|------|------|
| [`spec/`](../spec/readme.md) | What `ri3` does. Source of truth for behaviour. |
| `rfcs/` | How one step is built, and which decisions it makes. |
| [`todo.md`](../todo.md) | What is done and what is left, with milestones and their order. |

An RFC never overrides the spec. A decision about behaviour is written into
the spec file of its topic, in the same change as the RFC or when the RFC is
accepted; the RFC records why.

## Process

1. Write `rfcs/NNNN-short-name.md` from the [template](template.md), with
   status `draft`. `NNNN` is the next free number, four digits; the
   first line of the list under the title repeats it: `- RFC: NNNN`.
2. Discuss and change it until the open questions are answered or moved
   out of scope.
3. The user accepts it: status `accepted`. Changes after that need a new
   approval and a note in the RFC.
4. Build it, step by step as its implementation plan says. When done,
   status `done`, and the milestone in `todo.md` is updated.

An RFC that will not be built gets `rejected` or `replaced by NNNN`, and
stays in the directory with its reason.

## Statuses

| Status | Meaning |
|--------|---------|
| `draft` | Being written or discussed. |
| `accepted` | Approved; may be built. |
| `done` | Built and merged. |
| `rejected` | Will not be built; the RFC says why. |
| `replaced by NNNN` | Another RFC took its place. |

## Template

[`template.md`](template.md) is the start of every RFC: copy it to
`rfcs/NNNN-short-name.md` and fill in its sections.

Write like the spec: short sentences, plain words, no numbers in headings.
Aim for about 150 lines: an RFC is read in full by whoever builds it, so
every line is paid for again in each session that builds a step. Say a
thing once, in the section it belongs to; leave out what the spec already
says and point to it instead.
Sections that do not apply may be left out.