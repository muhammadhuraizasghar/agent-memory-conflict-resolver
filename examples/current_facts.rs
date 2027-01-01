//! The agent read path: collapse a whole memory store to the one
//! value the agent should currently believe per subject/predicate,
//! and treat an escalated group (`value: None`) as "ask, do not act".
//!
//! Run: cargo run --release --example current_facts

use agent_memory_conflict_resolver::{current_facts, MemoryRecord, Policy};

fn main() {
    let now: i64 = 1_798_000_000;
    let day: i64 = 86_400;
    let store = vec![
        // Consistent group: duplicates agree, newest record is cited.
        MemoryRecord::new("m1", "user", "city", "Lahore", "user", 0.95, now - 90 * day),
        MemoryRecord::new("m2", "user", "city", "lahore.", "tool:crm", 0.6, now - day),
        // Contested but decidable: the official document outranks the
        // fresh agent summary under the weighted policy.
        MemoryRecord::new("m3", "company", "refund_days", "14", "agent-summary", 0.4, now - day),
        MemoryRecord::new("m4", "company", "refund_days", "30", "doc:handbook", 0.9, now - 60 * day),
        // Contested and too close to call: equal trust, equal age.
        MemoryRecord::new("m5", "user", "diet", "vegetarian", "user", 0.9, now - 10 * day),
        MemoryRecord::new("m6", "user", "diet", "non-vegetarian", "user", 0.9, now - 10 * day),
    ];

    for fact in current_facts(&store, Policy::Weighted { margin_milli: 50 }, now) {
        match (&fact.value, &fact.record_id) {
            (Some(value), Some(id)) => println!(
                "{}.{} = {value:?} (from {id}{})",
                fact.subject,
                fact.predicate,
                if fact.contested { ", contested" } else { "" }
            ),
            _ => println!(
                "{}.{} = ASK USER (contested, no safe value to act on)",
                fact.subject, fact.predicate
            ),
        }
    }
}
