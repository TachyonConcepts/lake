//! A sea for input nobody can size in advance: batches of log lines, each
//! split into fields and kept until the batch is done. Every batch is
//! bigger than the last; the sea grows to fit and settles.

use lake::Sea;

struct Entry<'a> {
    level: &'a str,
    message: &'a str,
}

fn main() {
    let mut sea = Sea::new();
    for (batch, lines) in [(1, 300), (2, 3000), (3, 3000), (4, 30_000), (5, 30_000)] {
        let log = make_log(lines);
        let entries = parse(&sea, &log);
        let errors = entries.iter().filter(|e| e.level == "ERROR").count();
        let longest = entries.iter().map(|e| e.message.len()).max().unwrap_or(0);
        println!(
            "batch {batch}: {} lines, {errors} errors, longest message {longest} bytes, {sea:?}",
            entries.len()
        );
        // One chunk for the whole batch stays: a batch no bigger than one
        // before it does not call the allocator.
        sea.reset();
    }
}

/// Every line as an `Entry`, with its strings, all in the sea.
fn parse<'a>(sea: &'a Sea, log: &str) -> &'a [Entry<'a>] {
    let mut lines = log.lines();
    sea.alloc_slice_fill_with(log.lines().count(), |_| {
        let line = lines.next().unwrap_or_default();
        let (level, message) = line.split_once(' ').unwrap_or((line, ""));
        Entry {
            level: sea.alloc_str(level),
            message: sea.alloc_str(message),
        }
    })
}

fn make_log(lines: usize) -> String {
    let mut log = String::new();
    for i in 0..lines {
        let level = if i % 17 == 0 { "ERROR" } else { "INFO" };
        log.push_str(level);
        log.push_str(" request ");
        log.push_str(&i.to_string());
        log.push_str(" took ");
        log.push_str(&(i * 7 % 500).to_string());
        log.push_str(" ms\n");
    }
    log
}
