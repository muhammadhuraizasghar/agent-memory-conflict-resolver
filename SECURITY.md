# Security Policy

## Reporting a vulnerability

Please report suspected vulnerabilities privately through GitHub's
private vulnerability reporting for this repository, or by opening an
issue that describes the impact without including exploit details or
real user memory data. Do not paste production memory records into a
public issue: records handled by this crate routinely contain personal
facts about a user.

## What this crate is, and is not

This crate is a decision aid over records the caller already holds. It
is not an access-control layer, and a resolution result is not proof
that a fact is true. The security properties it does aim to provide:

- **No silent guessing on close calls.** Under the weighted policy,
  when the top two disagreeing values score within the configured
  margin, the result is `Decision::AskUser`, not a coin flip. Callers
  must surface that escalation instead of treating it as a resolution.
- **Fail-closed trust handling.** Trust scores are caller-supplied
  inputs in `[0.0, 1.0]`. Non-finite trust values (`NaN`, infinities)
  are rejected by `parse_records` and sanitized to `0.0` by
  `MemoryRecord::new`, so a malformed record can never win a conflict
  by poisoning the score comparison.
- **Auditable output.** `resolutions_json` escapes quotes, backslashes
  and control characters, so a hostile memory value (for example one
  containing a newline or a quote) cannot break out of its JSON string
  and forge audit-log entries.

## Caller responsibilities

- **Trust scores are only as honest as their source.** If an attacker
  can write records with a high trust value or a forged `source`
  label, they can win conflicts. Authenticate writes to the memory
  store and assign trust by source class in your own code; never copy
  a trust value from untrusted input.
- **Provenance is free text.** The `provenance` field is recorded for
  audit, not verified. Treat it as untrusted when rendering it in a
  UI or log viewer.
- **Timestamps are inputs.** `recorded_at` and the injected `now`
  drive recency scoring. A record with a future timestamp is treated
  as brand new, so validate timestamps at ingestion if your threat
  model includes backdated or future-dated writes.
- **Memory contents are sensitive.** Conflict reports and the JSON
  audit log contain the competing values themselves. Store and
  transmit them with the same care as the memory store.

## Supported versions

Only the latest release on the `main` branch receives security fixes.
The crate has no external dependencies, so there is no dependency
surface to audit beyond the Rust standard library.
