# Changelog

## Unreleased
- Hardening: non-finite trust (`NaN`/inf) is rejected by `parse_records`
  and sanitized to `0.0` by `MemoryRecord::new`, so a malformed record
  cannot win a conflict by poisoning score comparisons
- Audit JSON now escapes control characters (newline, tab, and other
  C0 controls) in addition to quotes and backslashes
- `parse_records` preserves `|` characters inside the free-text
  provenance field instead of truncating at the first one
- Added `SECURITY.md` (trust/provenance threat model, caller
  responsibilities) and `docs/architecture.md` (pipeline, scoring,
  escalation and evaluation harness)

## 0.1.0
- Conflict detection over (subject, predicate) groups with value normalization
- Policies: newest-wins, trusted-source-wins, weighted trust+recency with ask-user escalation
- CLI: demo, eval, resolve (text/JSON audit log)
- Labeled evaluation suite (8 cases) and benchmark example
