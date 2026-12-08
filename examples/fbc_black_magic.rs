// FBC!: a value that lives as long as the program, set up once and shared
// with every thread.
//
// The 0.2 version of this example handed one `&mut Vec` to three threads
// at once and hoped the gods of undefined behavior would bless the
// machine. This one needs no blessing: it changes the value while it is
// still the only owner, then shares it read-only.
//
//     cargo run --example fbc_black_magic

use std::thread;

struct Config {
    greeting: String,
    workers: usize,
}

fn main() {
    let config = lake::FBC!(Config {
        greeting: "👁 I see everything...".to_string(),
        workers: 1
    });
    // Still the only owner: change whatever.
    config.workers = 3;
    config
        .greeting
        .push_str(" and this buffer lives forever 🔮");

    // From here on, everybody reads.
    let config: &'static Config = config;
    let handles: Vec<_> = (0..config.workers)
        .map(|i| thread::spawn(move || println!("[thread {i}] {}", config.greeting)))
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}
