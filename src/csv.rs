//! Port of time.pd's `to-csv`: one row per segment, whole minutes,
//! comment suffixed with `-{i}` (i = the segment's ordinal for that comment).

use crate::db::Task;
use crate::time::{fmt_date, whole_minutes};
use std::collections::HashMap;
use std::io::Write;

pub fn write(out: &mut impl Write, tasks: &[Task], offset: i64) -> std::io::Result<()> {
    writeln!(out, "date, minutes, hours, cost, comment")?;
    let mut seen: HashMap<(&str, &str), usize> = HashMap::new();
    let (mut tot_min, mut tot_cost) = (0i64, 0f64);

    // Running segments are skipped: they have no final length yet.
    for t in tasks.iter().filter(|t| t.elapsed.is_some()) {
        let i = seen.entry((&t.client, &t.comment)).or_insert(0);
        *i += 1;
        let mins = whole_minutes(t.elapsed.unwrap_or(0));
        let hours = mins as f64 / 60.0;
        let cost = hours * t.rate;
        tot_min += mins;
        tot_cost += cost;
        writeln!(
            out,
            "{},{},{:.2},{:.2},{}-{}",
            fmt_date(t.start, offset),
            mins,
            hours,
            cost,
            t.comment,
            i
        )?;
    }
    writeln!(
        out,
        "---,{},{:.2},{:.2}, total",
        tot_min,
        tot_min as f64 / 60.0,
        tot_cost
    )
}
