# Title

- RFC: NNNN
- Status: draft
- Spec: spec files and sections it is based on or changes

<!-- Add the RFC to the table in readme.md and run dev/rfc-summary.sh. -->

## Summary

One paragraph: what changes.

## Motivation

Why now; what is missing or broken without it.

## Scope

In and out of this RFC.

## Guide-level explanation

How the user sees and uses it: an example config, a screen, a command and
its output. No internals. It moves into the user documentation
([`readme.md`](../readme.md)) when the RFC is built.

## Reference-level explanation

What exactly is built: every field, message, limit, error, state and edge
case, precise enough to implement and test. Mark choices the spec does not
make with **(proposal)**.

The detailed behaviour is written in one place only. While a part is not
built, its text is here. The step that builds the part moves that text
into `spec/` and leaves only links to it here
(`[Voltage memory](../spec/preproc.md#voltage-memory)`). So `spec/`
describes what is built, and a built RFC holds the motivation, the plan
and the decisions, not a second copy of the spec.

## Dependencies

New libraries and why (omit if none).

## Testing

What is tested and how.

## Implementation plan

Steps in build order. Each step leaves a working, tested state. Its
status is `todo`, `in progress` or `done`, with the commits when done; it
is updated in the same change that builds the step, and a step is `done`
only when its tests pass. A part of a step that is left for later becomes
a step of its own.

1. **Name**
   - Status: todo
   - Files: Files created or changed
   - Result: What works after it
   - Tests: What is tested

## Open questions

Decisions still needed from the user.
