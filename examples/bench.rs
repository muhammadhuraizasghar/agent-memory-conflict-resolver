use agent_memory_conflict_resolver::*;
use std::time::Instant;

fn main() {
    let now = 1_798_000_000i64;
    // 1,000 subjects x 4 records each, half conflicting.
    let mut records = Vec::new();
    for i in 0..1000 {
        for j in 0..4 {
            let value = if i % 2 == 0 && j == 3 { "new" } else { "old" };
            records.push(MemoryRecord::new(
                &format!("m{i}-{j}"),
                &format!("subject-{i}"),
                "status",
                value,
                "user",
                0.9,
                now - (j as i64) * 86_400,
            ));
        }
    }
    let policy = Policy::Weighted { margin_milli: 50 };
    let iters = 200;
    let start = Instant::now();
    let mut total = 0usize;
    for _ in 0..iters {
        total += resolve_all(&records, policy, now).len();
    }
    let elapsed = start.elapsed();
    println!(
        "{} records, {} resolutions/run, {} runs in {:?} ({:.1} us/run, {:.0} ns/record)",
        records.len(),
        total / iters,
        iters,
        elapsed,
        elapsed.as_secs_f64() * 1e6 / iters as f64,
        elapsed.as_secs_f64() * 1e9 / (iters * records.len()) as f64
    );
}
