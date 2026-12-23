# CPU Limit Setting Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A card on Pulse's Settings page that shows and sets the Windows maximum processor state of the active power plan, separately for plugged in and on battery.

**Architecture:** A new `telemetry::power` module wraps the Windows power API (`powrprof.dll`) behind `read()` and `set()`. The UI reads on a worker thread when Settings opens and after each write, receives the result through the existing `Event` channel, and paints preset buttons that send `Hit::Limit`.

**Tech Stack:** Rust 2024, `windows-sys` 0.61, Direct2D painting already in `ui`.

**Spec:** `docs/superpowers/specs/2026-12-23-cpu-limit-setting-design.md`

## Global Constraints

- Presets are exactly `50, 60, 70, 80, 90, 99, 100`. `set` rejects anything outside `50..=100` before calling Windows.
- Pulse stays unelevated. A refused write is reported, never retried with administrator rights.
- No Pulse settings file. Windows stores the value.
- No confirmation dialog for a limit change.
- The 85% warning threshold (`state/src/diagnostics.rs:185`, `ui/src/screens.rs:292`) is not touched.
- Gates, as in `.github/workflows/windows.yml`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `cargo build --release --locked`.
- Automated tests never change a power setting. Only `power_probe` writes, and it writes the value it just read.

## Review Focus

1. Windows refuses the write (policy or permissions): the notice shows the Windows error text and the card still shows the real value after the re-read.
2. Current value is not a preset (85%, for example): the value is shown as text and no button is highlighted.
3. Read fails (no active scheme, API error): the card shows "Not available" and draws no buttons.
4. Out-of-range request (49, 101, 0): `set` returns an error without calling Windows. Pinned by `rejects_values_outside_the_offered_range` in Task 1.
5. Minimum window width 940 px: both rows of seven buttons fit without overlapping the value text.

Items 1, 2, 3 and 5 are checked live in Task 3; the UI paints through Direct2D and has no test harness for the Settings page.

---

### Task 1: `telemetry::power`

**Files:**
- Create: `telemetry/src/power.rs`
- Create: `telemetry/examples/power_probe.rs`
- Modify: `telemetry/src/lib.rs:486-494` (add `pub mod power;`)
- Modify: `Cargo.toml:14-22` (add the `windows-sys` features the power functions need: `Win32_System_Power`, plus `Win32_System_Registry` if the signatures require `HKEY`)

**Interfaces:**
- Produces:
  - `pub const PRESETS: [u32; 7] = [50, 60, 70, 80, 90, 99, 100];`
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Source { Ac, Dc }` with `pub fn label(self) -> &'static str` returning `"when plugged in"` / `"on battery"`
  - `#[derive(Clone, Debug, Default, PartialEq, Eq)] pub struct Limits { pub plan: String, pub ac: u32, pub dc: u32 }`
  - `pub fn read() -> Result<Limits, String>`
  - `pub fn set(source: Source, percent: u32) -> Result<(), String>`

- [ ] **Step 1: Write the failing tests** in `telemetry/src/power.rs`

```rust
#[test]
fn rejects_values_outside_the_offered_range() {
    for v in [0, 49, 101, u32::MAX] {
        assert_eq!(set(Source::Ac, v), Err("CPU limit must be 50 to 100%".into()));
        assert_eq!(set(Source::Dc, v), Err("CPU limit must be 50 to 100%".into()));
    }
}
#[test]
fn presets_stay_inside_the_accepted_range() {
    assert!(PRESETS.iter().all(|v| (50..=100).contains(v)));
}
#[test]
fn reads_percentages_when_available() {
    // Hosted runners may expose no power scheme. Only check what was read.
    if let Ok(l) = read() {
        assert!(l.ac <= 100 && l.dc <= 100);
    }
}
```

- [ ] **Step 2: Run** `cargo test -p telemetry power` — expected: does not compile (`set`, `read`, `Source`, `PRESETS` undefined).

- [ ] **Step 3: Implement `read` and `set`.**
  - Subgroup GUID `54533251-82be-4824-96c1-47b60b740d00`, setting GUID `bc5038f7-23e0-4960-96da-33abaf5935ec`, declared locally.
  - `read`: `PowerGetActiveScheme` (free the returned pointer with `LocalFree`), `PowerReadACValueIndex`, `PowerReadDCValueIndex`, `PowerReadFriendlyName` for `plan` (fall back to `"Active"` when the name cannot be read).
  - `set`: range check first, then `PowerWriteACValueIndex` or `PowerWriteDCValueIndex`, then `PowerSetActiveScheme` on the same scheme so the value takes effect.
  - A non-zero return becomes `std::io::Error::from_raw_os_error(code).to_string()`.

- [ ] **Step 4: Run** `cargo test -p telemetry power` — expected: 3 passed.

- [ ] **Step 5: Write `telemetry/examples/power_probe.rs`.** It prints `read()`, calls `set(Source::Ac, before.ac)` only when `before.ac` is inside `50..=100` (otherwise prints that the write was skipped), reads again and asserts the limits are unchanged.

- [ ] **Step 6: Run** `cargo run -p telemetry --example power_probe` from an unelevated shell — expected: the same limits printed twice and a line saying the unchanged write succeeded. Cross-check with `powercfg /query SCHEME_CURRENT SUB_PROCESSOR PROCTHROTTLEMAX`.

- [ ] **Step 7: Commit** `telemetry/src/power.rs telemetry/src/lib.rs telemetry/examples/power_probe.rs Cargo.toml Cargo.lock`.

### Task 2: Settings card

**Files:**
- Modify: `ui/src/lib.rs` (`Hit` at 34, `Event` at 63, `App` at 79, `App::new` at 216, `tick` at 271, `click` at 446, `navigate` at 635)
- Modify: `ui/src/screens.rs:235-247` (Settings arm)
- Modify: `DECISIONS.md`, `README.md:30`, `PROGRESS.md`

**Interfaces:**
- Consumes: everything Task 1 produces.
- Produces: `Hit::Limit(power::Source, u32)`, `Event::Power(Result<power::Limits, String>)`, `App.power: Option<Result<power::Limits, String>>` (`None` while loading), `App::load_power(&mut self)`, `App::limit(&mut self, source: power::Source, percent: u32)`.

- [ ] **Step 1: State and events.** Add the `Hit` and `Event` variants and the `power` field (initially `None`). `tick` stores `Event::Power` into `self.power`.

- [ ] **Step 2: `load_power`.** Demo mode sets `Some(Ok(Limits { plan: "Balanced".into(), ac: 100, dc: 99 }))` without touching Windows. Otherwise a worker thread sends `Event::Power(power::read())`. `navigate(3)` calls it.

- [ ] **Step 3: `limit`.** Demo mode shows `"Actions are disabled in demo mode"`. Otherwise a worker thread calls `power::set`, sends `Event::Notice` with the error text or `format!("CPU limit set to {percent}% {}", source.label())`, then sends `Event::Power(power::read())`. `click` routes `Hit::Limit(s, v)` here.

- [ ] **Step 4: Paint the card** below Theme (`y = 180`), same panel fill and radius:
  - title `"CPU limit"` (size 16, `c.fg`);
  - sub-line `format!("Windows maximum processor state  ·  {plan} plan  ·  stays after Pulse closes")` (size -13, `c.sub`);
  - two rows, `"Plugged in"` / `"On battery"`, the value as `"{v}%"`, then one `btn` per preset, right-aligned, `active` when the preset equals the value;
  - `Some(Err(_))` paints `"Not available"` and no buttons; `None` paints `"Reading…"`.

- [ ] **Step 5: Documents.**
  - `DECISIONS.md`: one line — Settings can set the Windows maximum processor state of the active power plan at the user's request; this is the one persistent system change Pulse makes, it stays unelevated, offers 50 to 100% only, and Windows keeps the value in the registry.
  - `README.md:30`: Settings switches the theme for the current session and sets the Windows CPU limit (maximum processor state) for plugged in and battery.
  - `PROGRESS.md`: one line once verification is done.

- [ ] **Step 6: Run all four gates** from Global Constraints — expected: all pass.

- [ ] **Step 7: Commit.**

### Task 3: Live check

- [ ] **Step 1:** Run `cargo run --release -- --demo`, open Settings: card shows fixture values, a click shows the demo notice.
- [ ] **Step 2:** Run the release build live at the minimum window size, open Settings: card shows the values `powercfg` reports, a value that is not a preset highlights no button, and nothing overlaps.
- [ ] **Step 3:** Changing a real value is the user's call. Report what was and was not exercised.
