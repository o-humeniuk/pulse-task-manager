# Decisions

- Git 2.56.1 and GitHub CLI 2.108.0 were present. Authentication returned a personal user account. Keep the existing installations.
- No Rust installation, MSVC tools or Windows SDK were detected. Requested only Rustlang.Rustup (stable x64 MSVC with rustfmt and Clippy) and Microsoft.VisualStudio.2022.BuildTools (x64/x86 VC tools and SDK 26100) through winget. Verify installations before building.
- Use a repository-local Git identity with a generic display name and the authenticated account's GitHub noreply commit address. Keep machine details, diagnostic output and screenshots out of source control.
- Target x64 Windows 11. Use one-second sampling and retain 60 points. Use dark theme initially and allow an in-memory theme switch. Avoid registry writes.
- Keep the main process unelevated. Check process identity and critical status before destructive actions. Refuse operations when safety cannot be established.
- Installed Rustup 1.29.3 with Rust 1.100.1 and Visual Studio Build Tools 17.14.47 with SDK 26100. Verified the component inventory and linked the first release executable. No other packages installed via winget.
- Group by executable name and show PID members in the inspector. High usage means 10 percent CPU, 20 percent GPU or 512 MiB working set. Process disk I/O reflects all Windows process transfer bytes. Do not infer per-process network rates from system totals.
- Store system-wide one-minute averages in a fixed ten-day ring beside the executable. No process, device or port identifiers are saved. Live readings include firmware-reported thermal zones where available. Leave gaps when closed and fall back to memory if the file is unavailable.
- Release lock requests a normal close of the selected application after rechecking file ownership. Forced termination requires another explicit action. Avoid remote handle closure and automatically closing unrelated applications. Port export creates a new CSV beside Pulse.
- Use a charcoal rounded tile with a white-to-mint waveform. Generate the icon resource at build time with Rust.
- Use local-only, explicitly selected destructive operations. Do not retry denied requests with blanket administrator privileges. Test Windows integrations against disposable child processes, test files and loopback sockets only.
- Keep trend samples in memory for up to 60 readings per process. Treat thresholds as hypotheses and distinguish shared host counters from container and distribution data.
- Use only explicitly requested, read-only snapshots for the local Docker CLI and WSL. Isolate Docker from remote contexts. Limit each query to ten seconds. Demo mode uses fixtures instead.
- Recheck socket ownership, process creation time and protections before closing or ending a port owner. Never stop a service or close a remote handle to free a port.
- Preserve Windows Task Manager. Use a single Pulse window per desktop. The user approved a one-time user PATH addition. The app makes no persistent PATH changes.
- Use the Processes table as the density reference. Names use 14 logical pixels, metrics 13 and muted PIDs 12. Show a count for grouped processes and sort those groups after individual PIDs. Keep Ctrl+D active without displaying a hint.
- Distribute v0.1.0 as an unsigned portable Windows x64 executable with a SHA-256 checksum. Remap local build paths before packaging. Fast-forward main after Windows checks pass to preserve the noreply identity on new commits.
