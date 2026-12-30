use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::Instant;
thread_local! {static SAMPLES:RefCell<[VecDeque<u64>;2]>=RefCell::new(Default::default());}
pub fn record(start: Instant, warm: bool) {
    let elapsed = start.elapsed().as_micros() as u64;
    SAMPLES.with(|data| {
        let mut data = data.borrow_mut();
        let times = &mut data[warm as usize];
        if times.len() == 128 {
            times.pop_front();
        }
        times.push_back(elapsed);
    });
}
pub fn summary() -> String {
    SAMPLES.with(|data| {
        let describe = |list: &VecDeque<u64>| {
            let mut samples: Vec<_> = list.iter().copied().collect();
            if samples.is_empty() {
                return "no samples".to_owned();
            }
            samples.sort_unstable();
            let n = samples.len();
            let percentile = |q: usize| samples[(n * q - 1) / 100] as f64 / 1000.;
            format!(
                "{} samples, median {:.2} ms, p95 {:.2} ms",
                n,
                percentile(50),
                percentile(95)
            )
        };
        let samples = data.borrow();
        format!(
            "Warm: {} · Create or restore: {}",
            describe(&samples[1]),
            describe(&samples[0])
        )
    })
}
