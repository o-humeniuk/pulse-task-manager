//! Proves the unelevated write path without changing the machine: the only
//! value written is the one that was just read.
use telemetry::power::{PRESETS, Source, read, set};
fn main() {
    let before = read().expect("read the active power plan");
    println!(
        "{} plan: {}% plugged in, {}% on battery",
        before.plan, before.ac, before.dc
    );
    let (low, high) = (PRESETS[0], PRESETS[PRESETS.len() - 1]);
    if !(low..=high).contains(&before.ac) {
        println!("Plugged-in value is outside {low} to {high}%. Write skipped.");
        return;
    }
    set(Source::Ac, before.ac).expect("write the unchanged plugged-in value");
    assert_eq!(read().expect("read again"), before);
    println!("Unchanged write succeeded without elevation. Limits are as before.");
}
