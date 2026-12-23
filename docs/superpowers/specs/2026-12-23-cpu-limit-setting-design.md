# CPU limit control on the Settings page

## Intent

A laptop that overheats under load can be cooled by lowering the Windows "Maximum processor state", but the option is awkward to reach. Pulse already shows load and thermal readings, so the limit should be adjustable from its Settings page while watching them.

## Goals

- Show the current Windows maximum processor state of the active power plan, separately for plugged in and on battery.
- Change either value with one click.
- Report a refused or failed change in the existing notice bar.

## Non-goals

- The 85% warning threshold in Diagnostics and on the overview tiles stays hardcoded.
- No minimum processor state, no power plan switching, no per-process CPU caps.
- No automatic throttling driven by temperature.
- No settings file for Pulse. Windows stores the value itself.

## Anti-goals

- A value that makes the machine unusable. The lowest offered value is 50%.
- A silent change. Every write is a visible click on a labelled button and ends in a notice.
- Elevation. Pulse stays unelevated; if Windows refuses the write, Pulse says so and does not retry with administrator rights.

## Approaches

1. **Windows power API through `windows-sys` (picked).** `PowerGetActiveScheme`, `PowerReadACValueIndex` / `PowerReadDCValueIndex`, `PowerWriteACValueIndex` / `PowerWriteDCValueIndex`, then `PowerSetActiveScheme` to apply. Fits how `telemetry` already calls Windows, returns real error codes, starts no process.
2. **Run `powercfg.exe`.** Rejected: slower, and its output is localized text that has to be parsed.
3. **Throttle inside Pulse (job objects, per-process rate limits).** Rejected: a different feature that only limits chosen processes and does not stop turbo boost.

## Design

### Settings page

A second card under Theme:

```
┌────────────────────────────────────────────────────────────────────┐
│ Theme                                              [ Dark ] [Light] │
└────────────────────────────────────────────────────────────────────┘
┌────────────────────────────────────────────────────────────────────┐
│ CPU limit                                                           │
│ Windows maximum processor state · Balanced plan · stays after Pulse │
│ closes                                                              │
│ Plugged in   85%        [50] [60] [70] [80] [90] [99] [100]         │
│ On battery   99%        [50] [60] [70] [80] [90] [99] [100]         │
└────────────────────────────────────────────────────────────────────┘
```

- The button matching the current value is highlighted. A value that is not a preset (85%, for example) shows as text with no button highlighted.
- 99% is offered because any value below 100% normally stops turbo boost, which is the main heat source. This depends on the hardware.
- If the value cannot be read, the card shows "Not available" and the buttons are not drawn.
- The card fits the minimum window width of 940 px.

### Behaviour

- Values are read when the Settings page opens and after every write, on a worker thread, and delivered through the existing event channel.
- A click writes the value to the active plan, re-applies the plan, re-reads, and shows a notice such as "CPU limit set to 80% when plugged in". A failure shows the Windows error text.
- No confirmation dialog: the change is not destructive and one more click reverts it.
- Demo mode shows fixture values; a click shows "Actions are disabled in demo mode".

### Code

- `telemetry/src/power.rs` (new): `Limits { plan: String, ac: u32, dc: u32 }`, `read() -> Result<Limits, String>`, `set(source: Source, percent: u32) -> Result<(), String>`. `set` rejects values outside 50..=100.
- `Cargo.toml`: add the `windows-sys` feature the power functions need.
- `ui/src/lib.rs`: `Hit::Limit(Source, u32)`, `Event::Power(Result<Limits, String>)`, a `power` field on `App`, a read in `navigate(3)`.
- `ui/src/screens.rs`: the card.
- `DECISIONS.md`: record the exception to "avoid registry writes" — the user asked for this control, Windows keeps power plan values in the registry, and the change outlasts Pulse.
- `README.md`: extend the Settings line.

### Verification

- Unit tests: range check in `set`, preset highlighting.
- `telemetry/examples/power_probe.rs`: reads the limits, writes the plugged-in value back unchanged, and re-reads. This proves the unelevated write path without changing the machine.
- Format, Clippy with warnings denied, tests and release build, as in CI.
- Manual: change a value in Pulse, confirm with `powercfg /query`, set it back.

## Open points to confirm while building

- An unelevated write is expected to work for the current user's plan. The probe checks this first; if Windows refuses, the control becomes read-only with an explanation and this document is updated.
- A group policy or a Windows 11 power mode overlay can override the plan value. Pulse shows the plan value only.
