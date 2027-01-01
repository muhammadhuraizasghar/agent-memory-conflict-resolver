//! Detect and resolve contradictory long-term memories in LLM agents.
//!
//! Agents accumulate facts from users, tools, documents and their own
//! summaries. Over time those facts contradict each other: a user moves
//! city, a preference changes, a tool returns a stale value. Acting on
//! the wrong memory is a silent failure. This crate groups memories by
//! `(subject, predicate)`, flags groups whose values disagree, and
//! resolves each conflict under an explicit policy with a full audit
//! trail, so every decision can be inspected and replayed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// One stored fact with provenance.
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryRecord {
    pub id: String,
    pub subject: String,
    pub predicate: String,
    pub value: String,
    /// Where the fact came from, e.g. "user", "tool:crm", "doc:handbook".
    pub source: String,
    /// Source trust in `[0.0, 1.0]`.
    pub trust: f64,
    /// Unix seconds when the fact was recorded.
    pub recorded_at: i64,
    /// Free-text provenance note (conversation id, document version...).
    pub provenance: String,
}

impl MemoryRecord {
    pub fn new(
        id: &str,
        subject: &str,
        predicate: &str,
        value: &str,
        source: &str,
        trust: f64,
        recorded_at: i64,
    ) -> Self {
        Self {
            id: id.into(),
            subject: subject.into(),
            predicate: predicate.into(),
            value: value.into(),
            source: source.into(),
            // Fail closed: a non-finite trust (NaN/inf) must never win
            // a conflict by poisoning score comparisons.
            trust: if trust.is_finite() { trust.clamp(0.0, 1.0) } else { 0.0 },
            recorded_at,
            provenance: String::new(),
        }
    }
    pub fn with_provenance(mut self, note: &str) -> Self {
        self.provenance = note.into();
        self
    }
    /// Trust as scoring must see it. Fields are public, so a caller
    /// can assign `record.trust = f64::NAN` (or 9.5) after
    /// construction and bypass the sanitization in `new`; scoring
    /// therefore re-sanitizes instead of trusting the stored value.
    pub fn effective_trust(&self) -> f64 {
        if self.trust.is_finite() { self.trust.clamp(0.0, 1.0) } else { 0.0 }
    }
    fn key(&self) -> (String, String) {
        (normalize(&self.subject), normalize(&self.predicate))
    }
}

/// Lowercase, trim, collapse whitespace and strip trailing punctuation
/// so "Lahore " and "lahore." compare equal.
pub fn normalize(s: &str) -> String {
    s.trim()
        .trim_end_matches(['.', ',', ';'])
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A group of records about the same subject/predicate that disagree.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    pub subject: String,
    pub predicate: String,
    pub records: Vec<MemoryRecord>,
    /// Distinct normalized values, sorted.
    pub values: Vec<String>,
}

/// Group records and return only the groups with >1 distinct value.
/// Consistent duplicates are not conflicts.
pub fn detect_conflicts(records: &[MemoryRecord]) -> Vec<Conflict> {
    let mut groups: BTreeMap<(String, String), Vec<MemoryRecord>> = BTreeMap::new();
    for r in records {
        groups.entry(r.key()).or_default().push(r.clone());
    }
    let mut out = Vec::new();
    for ((subject, predicate), mut recs) in groups {
        let mut values: Vec<String> = recs.iter().map(|r| normalize(&r.value)).collect();
        values.sort();
        values.dedup();
        if values.len() > 1 {
            // Deterministic order even for equal timestamps, so the
            // audit trail does not depend on input ordering.
            recs.sort_by(|a, b| {
                a.recorded_at.cmp(&b.recorded_at).then_with(|| a.id.cmp(&b.id))
            });
            out.push(Conflict { subject, predicate, records: recs, values });
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// Most recently recorded value wins.
    NewestWins,
    /// Highest-trust source wins; ties broken by recency.
    TrustedSourceWins,
    /// Score = trust * recency-decay; if the top two are within
    /// `margin`, escalate to the user instead of guessing.
    Weighted { margin_milli: u32 },
}

impl fmt::Display for Policy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Policy::NewestWins => write!(f, "newest-wins"),
            Policy::TrustedSourceWins => write!(f, "trusted-source-wins"),
            Policy::Weighted { .. } => write!(f, "weighted"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Resolved { winner_id: String, value: String },
    /// Too close to call; a human must decide.
    AskUser { candidate_ids: Vec<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resolution {
    pub subject: String,
    pub predicate: String,
    pub policy: Policy,
    pub decision: Decision,
    /// Per-record score used by the policy, in conflict record order.
    pub scores: Vec<(String, f64)>,
    pub reason: String,
}

/// Recency decay with a 30-day half-life, relative to `now`.
pub fn recency_weight(recorded_at: i64, now: i64) -> f64 {
    // Saturating: recorded_at = i64::MIN (corrupt import) must not
    // overflow the subtraction; it simply reads as extremely old.
    let age_days = (now.saturating_sub(recorded_at).max(0) as f64) / 86_400.0;
    0.5_f64.powf(age_days / 30.0)
}

pub fn score(record: &MemoryRecord, policy: Policy, now: i64) -> f64 {
    match policy {
        Policy::NewestWins => record.recorded_at as f64,
        Policy::TrustedSourceWins => record.effective_trust() * 1e12 + record.recorded_at as f64,
        // Trust dominates, recency breaks stale-vs-fresh: a 60-day-old
        // official document must still beat yesterday's agent summary.
        Policy::Weighted { .. } => {
            0.7 * record.effective_trust() + 0.3 * recency_weight(record.recorded_at, now)
        }
    }
}

/// Resolve one conflict. `now` is injected so results are reproducible.
pub fn resolve(conflict: &Conflict, policy: Policy, now: i64) -> Resolution {
    if conflict.records.is_empty() {
        // Conflict is a public struct, so callers can hand us an empty
        // one. Escalate with no candidates instead of panicking on
        // scored[0]; there is no value here anyone may act on.
        return Resolution {
            subject: conflict.subject.clone(),
            predicate: conflict.predicate.clone(),
            policy,
            decision: Decision::AskUser { candidate_ids: Vec::new() },
            scores: Vec::new(),
            reason: "conflict contains no records; nothing to resolve".to_string(),
        };
    }
    let mut scored: Vec<(&MemoryRecord, f64)> =
        conflict.records.iter().map(|r| (r, score(r, policy, now))).collect();
    // Score first, then recency, then id: exact score ties must pick
    // the same winner regardless of the order records were stored in,
    // otherwise replaying the same store can flip a decision.
    scored.sort_by(|a, b| {
        // TrustedSourceWins compares trust first, then recency, as its
        // name promises. The flattened audit score (trust * 1e12 +
        // recorded_at) cannot express that: a 0.001 trust edge is
        // worth 1e9 score points, less than a 32-year timestamp gap,
        // so a fresher lower-trust record used to win.
        let primary = match policy {
            Policy::TrustedSourceWins => b
                .0
                .effective_trust()
                .partial_cmp(&a.0.effective_trust())
                .unwrap_or(std::cmp::Ordering::Equal),
            _ => b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal),
        };
        primary
            .then_with(|| b.0.recorded_at.cmp(&a.0.recorded_at))
            .then_with(|| a.0.id.cmp(&b.0.id))
    });
    let scores: Vec<(String, f64)> =
        conflict.records.iter().map(|r| (r.id.clone(), score(r, policy, now))).collect();

    let (decision, reason) = match policy {
        Policy::Weighted { margin_milli } if scored.len() > 1 => {
            let margin = margin_milli as f64 / 1000.0;
            // Escalate when any record that disagrees with the leader
            // scores within the margin, and name every such candidate:
            // in a three-way tie the user must see all three options,
            // not just the top two. Records agreeing with the leader
            // are not candidates; they do not change the choice.
            let leader_value = normalize(&scored[0].0.value);
            let challengers: Vec<&MemoryRecord> = scored[1..]
                .iter()
                .filter(|(r, v)| {
                    normalize(&r.value) != leader_value && (scored[0].1 - v).abs() <= margin
                })
                .map(|(r, _)| *r)
                .collect();
            if challengers.is_empty() {
                resolved(scored[0].0, policy)
            } else {
                let mut candidate_ids = vec![scored[0].0.id.clone()];
                candidate_ids.extend(challengers.iter().map(|r| r.id.clone()));
                (
                    Decision::AskUser { candidate_ids },
                    format!(
                        "top score {:.3} within margin {:.3} of {} challenger(s); escalating instead of guessing",
                        scored[0].1,
                        margin,
                        challengers.len()
                    ),
                )
            }
        }
        _ => resolved(scored[0].0, policy),
    };

    Resolution {
        subject: conflict.subject.clone(),
        predicate: conflict.predicate.clone(),
        policy,
        decision,
        scores,
        reason,
    }
}

fn resolved(winner: &MemoryRecord, policy: Policy) -> (Decision, String) {
    (
        Decision::Resolved { winner_id: winner.id.clone(), value: winner.value.clone() },
        format!(
            "{}: '{}' from {} (trust {:.2}, recorded {})",
            policy, winner.value, winner.source, winner.effective_trust(), winner.recorded_at
        ),
    )
}

/// Resolve every conflict in a memory store.
pub fn resolve_all(records: &[MemoryRecord], policy: Policy, now: i64) -> Vec<Resolution> {
    detect_conflicts(records).iter().map(|c| resolve(c, policy, now)).collect()
}

/// The value an agent should currently believe for one
/// `(subject, predicate)` group, across the whole store.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrentFact {
    pub subject: String,
    pub predicate: String,
    /// `None` when the group is contested and the policy escalated;
    /// the caller must ask rather than act on a guessed value.
    pub value: Option<String>,
    /// Record the value came from; `None` exactly when `value` is.
    pub record_id: Option<String>,
    /// True when the group held more than one distinct value.
    pub contested: bool,
}

/// Collapse a whole memory store to one current fact per
/// `(subject, predicate)` group, sorted by group. Consistent groups
/// report their newest record; contested groups go through
/// [`resolve`], so an escalation surfaces as `value: None` instead
/// of silently picking a side. This is the read path an agent loop
/// wants before acting; `resolve_all` remains the audit path that
/// only reports conflicts.
pub fn current_facts(records: &[MemoryRecord], policy: Policy, now: i64) -> Vec<CurrentFact> {
    let mut groups: BTreeMap<(String, String), Vec<MemoryRecord>> = BTreeMap::new();
    for r in records {
        groups.entry(r.key()).or_default().push(r.clone());
    }
    let mut out = Vec::new();
    for ((subject, predicate), mut recs) in groups {
        let mut values: Vec<String> = recs.iter().map(|r| normalize(&r.value)).collect();
        values.sort();
        values.dedup();
        if values.len() <= 1 {
            recs.sort_by(|a, b| a.recorded_at.cmp(&b.recorded_at).then_with(|| a.id.cmp(&b.id)));
            let newest = recs.last().expect("group is non-empty");
            out.push(CurrentFact {
                subject,
                predicate,
                value: Some(newest.value.clone()),
                record_id: Some(newest.id.clone()),
                contested: false,
            });
        } else {
            let conflict = Conflict { subject: subject.clone(), predicate: predicate.clone(), records: recs, values };
            let (value, record_id) = match resolve(&conflict, policy, now).decision {
                Decision::Resolved { winner_id, value } => (Some(value), Some(winner_id)),
                Decision::AskUser { .. } => (None, None),
            };
            out.push(CurrentFact { subject, predicate, value, record_id, contested: true });
        }
    }
    out
}

/// Parse one record per line: `id|subject|predicate|value|source|trust|recorded_at|provenance`
/// (provenance optional). Lines starting with `#` are comments.
pub fn parse_records(text: &str) -> Result<Vec<MemoryRecord>, String> {
    // Files saved by Windows editors often start with a UTF-8 BOM;
    // left in place it becomes part of the first id (or stops a
    // leading comment line being recognised as a comment).
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let p: Vec<&str> = line.split('|').collect();
        if p.len() < 7 {
            return Err(format!("line {}: expected at least 7 |-separated fields", n + 1));
        }
        // An empty id/subject/predicate/value/source is malformed input,
        // not a fact: it would group under ("", "") and could surface
        // as a spurious conflict or an unidentifiable audit winner.
        for (field, value) in [
            ("id", p[0]),
            ("subject", p[1]),
            ("predicate", p[2]),
            ("value", p[3]),
            ("source", p[4]),
        ] {
            if value.trim().is_empty() {
                return Err(format!("line {}: {field} must not be empty", n + 1));
            }
            // Punctuation-only subject/predicate/value normalizes to "",
            // which would group or compare as an empty fact.
            if field != "id" && field != "source" && normalize(value).is_empty() {
                return Err(format!("line {}: {field} has no content after normalization", n + 1));
            }
        }
        // Duplicate ids make winner_id/candidate_ids in the audit log
        // ambiguous, so reject them at parse time.
        if !seen_ids.insert(p[0].trim().to_string()) {
            return Err(format!("line {}: duplicate id {:?}", n + 1, p[0].trim()));
        }
        let trust: f64 = p[5].trim().parse().map_err(|_| format!("line {}: bad trust", n + 1))?;
        if !trust.is_finite() {
            return Err(format!("line {}: trust must be finite", n + 1));
        }
        // Out-of-range trust in a file is a data error (9.5 for 0.95 is
        // the classic typo), not something to silently clamp to 1.0
        // and let win every conflict. MemoryRecord::new still clamps
        // for programmatic callers; the file format is strict.
        if !(0.0..=1.0).contains(&trust) {
            return Err(format!("line {}: trust {trust} outside [0, 1]", n + 1));
        }
        let at: i64 = p[6].trim().parse().map_err(|_| format!("line {}: bad recorded_at", n + 1))?;
        let mut r = MemoryRecord::new(p[0].trim(), p[1].trim(), p[2].trim(), p[3].trim(), p[4].trim(), trust, at);
        if p.len() > 7 {
            // Provenance is free text and may itself contain '|'.
            r.provenance = p[7..].join("|").trim().into();
        }
        out.push(r);
    }
    Ok(out)
}

/// Serialize records back to the pipe format [`parse_records`]
/// reads, one record per line, so a store can be exported, diffed
/// and re-imported. Fixed fields containing `|` or a newline cannot
/// be represented and are rejected with the record id instead of
/// silently producing a file that parses back as different facts;
/// provenance may contain `|` (it is the last field) but not a
/// newline. Trust is written via `effective_trust`, so the export
/// always satisfies the parser's `[0, 1]` rule.
pub fn serialize_records(records: &[MemoryRecord]) -> Result<String, String> {
    let mut out = String::new();
    for r in records {
        for (field, value) in [
            ("id", &r.id), ("subject", &r.subject), ("predicate", &r.predicate),
            ("value", &r.value), ("source", &r.source),
        ] {
            if value.contains('|') || value.contains('\n') || value.contains('\r') {
                return Err(format!("record {:?}: {field} contains '|' or a newline and cannot be serialized", r.id));
            }
        }
        if r.provenance.contains('\n') || r.provenance.contains('\r') {
            return Err(format!("record {:?}: provenance contains a newline and cannot be serialized", r.id));
        }
        out.push_str(&format!(
            "{}|{}|{}|{}|{}|{}|{}",
            r.id, r.subject, r.predicate, r.value, r.source,
            r.effective_trust(), r.recorded_at
        ));
        if !r.provenance.is_empty() {
            out.push('|');
            out.push_str(&r.provenance);
        }
        out.push('\n');
    }
    Ok(out)
}

fn esc(s: &str) -> String {
    // Escape everything JSON requires, including control characters:
    // a memory value containing a raw newline must not be able to
    // break the audit log's one-object-per-line shape.
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Render resolutions as JSON (audit log format, no external crates).
pub fn resolutions_json(resolutions: &[Resolution]) -> String {
    let mut s = String::from("[\n");
    for (i, r) in resolutions.iter().enumerate() {
        let decision = match &r.decision {
            Decision::Resolved { winner_id, value } => format!(
                "{{\"type\":\"resolved\",\"winner_id\":\"{}\",\"value\":\"{}\"}}",
                esc(winner_id),
                esc(value)
            ),
            Decision::AskUser { candidate_ids } => format!(
                "{{\"type\":\"ask_user\",\"candidate_ids\":[{}]}}",
                candidate_ids.iter().map(|c| format!("\"{}\"", esc(c))).collect::<Vec<_>>().join(",")
            ),
        };
        let scores = r
            .scores
            .iter()
            .map(|(id, v)| format!("{{\"id\":\"{}\",\"score\":{:.6}}}", esc(id), v))
            .collect::<Vec<_>>()
            .join(",");
        s.push_str(&format!(
            "  {{\"subject\":\"{}\",\"predicate\":\"{}\",\"policy\":\"{}\",\"decision\":{},\"scores\":[{}],\"reason\":\"{}\"}}",
            esc(&r.subject), esc(&r.predicate), r.policy, decision, scores, esc(&r.reason)
        ));
        if i + 1 < resolutions.len() {
            s.push(',');
        }
        s.push('\n');
    }
    s.push(']');
    s
}

/// Labeled evaluation: each case is a store plus the value that should
/// win (or `None` when the correct behaviour is to ask the user).
pub struct EvalCase {
    pub name: &'static str,
    pub records: Vec<MemoryRecord>,
    pub expected: Option<&'static str>,
}

pub fn eval_cases(now: i64) -> Vec<EvalCase> {
    let day: i64 = 86_400;
    let r = |id, subj, pred, val, src, trust, age_days: i64| {
        MemoryRecord::new(id, subj, pred, val, src, trust, now - age_days * day)
    };
    vec![
        EvalCase { name: "user moved city, newer user fact wins",
            records: vec![r("a","user","city","Lahore","user",0.95,90), r("b","user","city","Karachi","user",0.95,2)],
            expected: Some("Karachi") },
        EvalCase { name: "stale tool value vs fresh user correction",
            records: vec![r("a","user","email","old@example.com","tool:crm",0.6,1), r("b","user","email","new@example.com","user",0.95,5)],
            expected: Some("new@example.com") },
        EvalCase { name: "official document beats agent summary",
            records: vec![r("a","company","refund_days","14","agent-summary",0.4,1), r("b","company","refund_days","30","doc:handbook",0.9,60)],
            expected: Some("30") },
        EvalCase { name: "equal trust, opposite values, same age -> ask user",
            records: vec![r("a","user","diet","vegetarian","user",0.9,10), r("b","user","diet","non-vegetarian","user",0.9,10)],
            expected: None },
        EvalCase { name: "preference changed recently",
            records: vec![r("a","user","theme","light","user",0.9,120), r("b","user","theme","dark","user",0.9,1)],
            expected: Some("dark") },
        EvalCase { name: "low-trust scrape vs high-trust profile",
            records: vec![r("a","user","job_title","Intern","web-scrape",0.2,1), r("b","user","job_title","AI Engineer","user",0.95,30)],
            expected: Some("AI Engineer") },
        EvalCase { name: "consistent duplicates are not a conflict",
            records: vec![r("a","user","city","Lahore","user",0.9,10), r("b","user","city","lahore.","tool:crm",0.6,1)],
            expected: Some("NO_CONFLICT") },
        EvalCase { name: "two tools disagree, fresher trusted tool wins",
            records: vec![r("a","order","status","shipped","tool:warehouse",0.8,3), r("b","order","status","delivered","tool:carrier",0.85,0)],
            expected: Some("delivered") },
    ]
}

#[derive(Debug, Clone, PartialEq)]
pub struct EvalReport {
    pub total: usize,
    pub correct: usize,
    pub failures: Vec<String>,
}

pub fn run_eval(policy: Policy, now: i64) -> EvalReport {
    let cases = eval_cases(now);
    let mut correct = 0;
    let mut failures = Vec::new();
    for case in &cases {
        let conflicts = detect_conflicts(&case.records);
        let ok = match case.expected {
            Some("NO_CONFLICT") => conflicts.is_empty(),
            Some(want) => {
                conflicts.len() == 1
                    && matches!(&resolve(&conflicts[0], policy, now).decision,
                        Decision::Resolved { value, .. } if normalize(value) == normalize(want))
            }
            None => {
                conflicts.len() == 1
                    && matches!(resolve(&conflicts[0], policy, now).decision, Decision::AskUser { .. })
            }
        };
        if ok {
            correct += 1;
        } else {
            failures.push(case.name.to_string());
        }
    }
    EvalReport { total: cases.len(), correct, failures }
}
