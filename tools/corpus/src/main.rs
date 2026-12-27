//! `corpus [dir]`: the report of every phone in the corpus (default `$LUMEN_CORPUS`, else `.private/corpus`).
use std::path::PathBuf;

fn main() {
    let dir =
        std::env::args().nth(1).or_else(|| std::env::var("LUMEN_CORPUS").ok()).unwrap_or(".private/corpus".into());
    let phones = corpus::phones(&PathBuf::from(&dir));
    if phones.is_empty() {
        eprintln!("no phone folders in {dir}");
        std::process::exit(2);
    }
    let mut gaps = 0usize;
    // Each phone is read on its own: as many at once as there are cores, printed in order.
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: Vec<_> = phones.iter().map(|_| std::sync::OnceLock::new()).collect();
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get()) {
            s.spawn(|| {
                while let Some((p, out)) = {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    phones.get(i).zip(done.get(i))
                } {
                    let r = corpus::report(p);
                    let _ = out.set((r.gaps(), r.text()));
                }
            });
        }
    });
    for (n, text) in done.iter().filter_map(|d| d.get()) {
        gaps = gaps.saturating_add(*n);
        println!("{text}");
    }
    println!("{} phones, {gaps} gaps", phones.len());
}
