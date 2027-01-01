# agent-memory-conflict-resolver

Detect and resolve contradictory long-term memories in LLM agents with provenance, recency, and source-trust scoring, evaluated on labeled conflict cases.

Agents accumulate facts from users, tools, documents and their own summaries. Over time those facts contradict each other: a user moves city, a preference changes, a tool returns a stale value, an agent summary invents a policy number. Acting on the wrong memory is a silent failure — the agent sounds confident and is wrong. This Rust library + CLI groups memories by `(subject, predicate)`, flags groups whose values disagree, and resolves each conflict under an explicit policy with a full audit trail. When the evidence is too close to call, it escalates to the user instead of guessing.

```
$ cargo run --release -- demo
7 records, 3 conflict(s), policy=weighted

CONFLICT company.refund_days -> values ["14", "30"]
  m4 = "30"  source=doc:handbook trust=0.90 age_days=60
  m3 = "14"  source=agent-summary trust=0.40 age_days=1
  => RESOLVED m4 = "30"

CONFLICT user.city -> values ["karachi", "lahore"]
  m1 = "Lahore"  source=user trust=0.95 age_days=90
  m2 = "Karachi"  source=user trust=0.95 age_days=2
  => RESOLVED m2 = "Karachi"

CONFLICT user.diet -> values ["non-vegetarian", "vegetarian"]
  => ASK USER candidates=["m5", "m6"]
```

## Measured results

Labeled evaluation suite (8 cases: moved city, stale tool vs user correction, official document vs agent summary, equal-trust tie, changed preference, low-trust scrape, consistent duplicates, disagreeing tools):

```
$ cargo run --release -- eval
newest-wins          4/8 correct
trusted-source-wins  7/8 correct
weighted             8/8 correct
```

Recency alone fails half the cases — yesterday's low-trust scrape should not beat a trusted profile, and a fresh agent summary should not override the handbook. Trust alone fails the tie case, where the only correct behaviour is to ask. The weighted policy (0.7·trust + 0.3·recency-decay, 30-day half-life, escalate within a 0.05 margin) passes all eight.

Benchmark (`cargo run --release --example bench`): 4,000 records, 500 conflicts resolved per run, **~968 ns/record** — cheap enough to run on every memory write or read.

27 tests pass (`cargo test --release`). No external crates; standard library only.

## Policies

| Policy | Rule | Use when |
|---|---|---|
| `NewestWins` | Most recent value wins | Fast-changing facts from one trusted source |
| `TrustedSourceWins` | Highest trust wins, recency breaks ties | Authoritative sources exist (docs, user profile) |
| `Weighted { margin }` | 0.7·trust + 0.3·recency; escalate if top two within margin | Default for mixed-source agent memory |

## Usage

Library:

```rust
use agent_memory_conflict_resolver::*;

let records = vec![
    MemoryRecord::new("m1", "user", "city", "Lahore", "user", 0.95, 1_790_000_000),
    MemoryRecord::new("m2", "user", "city", "Karachi", "user", 0.95, 1_797_800_000),
];
let resolutions = resolve_all(&records, Policy::Weighted { margin_milli: 50 }, 1_798_000_000);
println!("{}", resolutions_json(&resolutions)); // audit log
```

CLI:

```bash
cargo run --release -- demo
cargo run --release -- eval
cargo run --release -- resolve examples/memories.txt
cargo run --release -- resolve examples/memories.txt --json
```

Record file format, one per line: `id|subject|predicate|value|source|trust|recorded_at|provenance`

The parser is strict about malformed input: empty `id`, `subject`,
`predicate`, `value` or `source` fields, duplicate ids, and
non-finite trust (`NaN`, `inf`) are rejected with the offending line
number, because each of those would otherwise corrupt grouping or
make the audit log's `winner_id` ambiguous. Provenance is free text
and may itself contain `|`.

Handling an escalation end to end (ask, record the confirmation as a
fresh high-trust memory, re-resolve) is a runnable example:

```bash
cargo run --release --example escalation_workflow
cargo run --release --example current_facts
```

The second example shows the read path an agent loop uses before
acting: one believed value per group, with an escalated group
reported as ask-the-user instead of a guessed value. Stores can be
exported back to the record format with `serialize_records`, which
rejects fields the format cannot represent (a `|` in a fixed field,
a newline in provenance) rather than writing a file that would
parse back as different facts. Imports accept a UTF-8 BOM, as
produced by Windows editors.

## Troubleshooting

- **`line N: duplicate id ...` / `... must not be empty`** — the
  record file has a malformed line; the error names the line and
  field. Ids must be unique across the whole file, not just within a
  subject.
- **Everything escalates to `AskUser`** — the margin is too wide for
  your trust calibration, or sources genuinely tie. Check the
  per-record `scores` in the audit JSON: if the gap you consider
  decisive is smaller than `margin_milli / 1000`, lower the margin;
  if scores tie exactly, the sources need differentiating trust
  values rather than a smaller margin.
- **A stale fact keeps winning** — its source trust is probably set
  too high relative to the fresher source. Trust dominates recency
  0.7/0.3 by design, so a 0.9-trust document beats a 0.4-trust
  summary for months. Recalibrate per source instead of switching
  to `NewestWins`, which fails half the labeled cases.
- **Two spellings of the same value conflict** — normalization covers
  case, surrounding whitespace and trailing `.` `,` `;` only.
  Abbreviations ("NYC" vs "New York") need canonicalization before
  records reach this crate; see Limitations.

## Design decisions

- **Escalation is a first-class outcome.** `Decision::AskUser` exists because silently picking between two equally trusted contradictory facts is how agents gaslight their users. Close calls go back to a human.
- **Trust dominates recency (0.7/0.3).** Pure recency decay let a 1-day-old agent summary (trust 0.4) beat a 60-day-old handbook (trust 0.9) in evaluation; the weighted blend fixes that while still letting a fresh user correction win.
- **Normalization before comparison.** `"Lahore "`, `"lahore."` and `"Lahore"` are the same value, not a conflict. Consistent duplicates from multiple sources are agreement, not noise.
- **Deterministic ties.** Exact score ties break by recency, then record id, so replaying the same store in a different order cannot flip a decision. Under `Weighted`, an exact tie still escalates: every candidate within the margin is named in `AskUser`, not just the top two.
- **Current facts read path.** `current_facts` collapses the whole store to one believed value per `(subject, predicate)` group; an escalated group reports `value: None` instead of a guess, so the agent asks instead of acting. `resolve_all` remains the audit path over conflicts only.
- **Trust is re-sanitized at scoring time.** Record fields are
  public, so `record.trust = f64::NAN` after construction would
  otherwise bypass `MemoryRecord::new` and poison comparisons;
  `effective_trust()` clamps finite values to `[0, 1]` and maps
  non-finite values to `0.0` wherever a score is computed.
- **Strict inputs.** The record file rejects out-of-range trust (a `9.5` typo for `0.95` is an error, not a clamp to 1.0) and punctuation-only fields that would normalize to an empty fact. The CLI likewise rejects unknown or extra arguments instead of ignoring them.
- **Injected clock.** `now` is a parameter everywhere, so resolutions are reproducible and testable; the audit JSON records policy, per-record scores and the reason.
- **Zero dependencies.** The core is small enough that serde/clap would be heavier than the logic. JSON output is hand-rendered with escaping.

## Limitations

- Conflict detection is exact on `(subject, predicate)` after normalization; it does not do semantic matching ("lives in" vs "city") or value equivalence beyond case/punctuation ("NYC" vs "New York"). An embedding-based matcher is the natural next layer.
- Trust scores are inputs, not learned. Garbage trust in, garbage resolution out — calibrate per source.
- The labeled suite is 8 hand-built cases: enough to separate the policies, not a statistical benchmark.

## Related projects

Part of an agent-reliability series: [agent-tool-call-policy-engine](https://github.com/muhammadhuraizasghar/agent-tool-call-policy-engine) (gate tool calls before execution), [rattle-verified-agent-budget-guard](https://github.com/muhammadhuraizasghar/rattle-verified-agent-budget-guard) (spend limits), [self-verifying-agent-runtime](https://github.com/muhammadhuraizasghar/self-verifying-agent-runtime) (verifier in the loop).

## License

PolyForm Noncommercial License 1.0.0 — free for local, personal, research, educational and other non-commercial use. Commercial use is forbidden without prior written permission. See [LICENSE](LICENSE).

Project document: [docs/agent-memory-conflict-resolver.pdf](docs/agent-memory-conflict-resolver.pdf)

If this is useful, a star helps other agent builders find it.
