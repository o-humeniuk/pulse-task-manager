# Pulse

Pulse is a native Windows task manager built with stable Rust, Win32, Direct2D and DirectWrite. It runs as a normal user, samples on a worker thread about once a second and falls back to software drawing when hardware rendering is unavailable.

## Getting started

Use a current stable x64 MSVC Rust toolchain, Visual Studio C++ Build Tools and a Windows SDK.

```powershell
cargo build --locked --release
cargo run --locked --release
```

For a synthetic process list suitable for screenshots, run `cargo run --locked --release -- --demo`. Demo mode skips live sampling and history writes. Process controls, file scans, DNS flushing and launching applications are disabled in this mode.

## Using Pulse

- **Processes** groups executables by name in Simple mode. Select a row and open Group to choose a specific instance. Pro shows PIDs with children indented under their parents. Sort a column with its heading. In Pro, the sort applies among siblings.
- **Search** with Ctrl+K. Enter a name or PID to filter processes. On the ports page, search endpoint information. Scroll the table with the mouse wheel or use the arrow and page keys.
- **Run New Task** accepts an application name or path. Press Enter to open it or Escape to cancel.
- **Performance** displays 60 live samples. Scroll for individual disks, network adapters, logical CPUs and available temperature sensors. Hover over a graph to inspect a reading. Temperature names come from Windows thermal zones. Their physical location depends on firmware.
- **Locks & Ports** lists TCP and UDP endpoints with local port filters. Export CSV creates a new file beside the application using the filtered rows. The Flush DNS command asks before clearing the system resolver cache.
- **File locks** accepts a local file or folder path. Release lock asks the selected app to close its windows. Save work if prompted and scan again. End process is a separate, destructive action.
- **Settings** switches the theme for the current session.

## Safety and measurement limits

Pulse confirms process changes and refuses operations on its own process, critical targets, protected sessions and identities it cannot verify. Tree termination validates the entire selected snapshot first, then works from descendants toward the root. A process can exit or start during an operation. Pulse does not replace the system task manager or install a service.

CPU percentages are normalized to the machine. Memory is the working set. Process I/O includes non-disk transfers, while system disk graphs use physical disk counters. Per-process network throughput is unavailable. A dash marks missing data. Group values aggregate available members. Hardware counters depend on the installed drivers and permissions.

Folder scans use Windows Restart Manager for regular files beneath a local folder. They exclude directory-only handles and junctions, and reject inaccessible or overlong paths and scans exceeding 10,000 entries. A close request can be declined by the receiving application.

## Local history

Pulse records one-minute averages of system-wide metrics in `pulse-history.csv` beside the executable. The fixed-size file holds up to ten days. It contains no process names, PIDs, endpoint lists, paths or device identifiers. The 24-hour view averages six-minute intervals and the ten-day view averages hours. Collection stops when Pulse closes. The unfinished minute may be lost. If the archive cannot be opened for writing, the session continues in memory. Close Pulse before removing the history file to reset it.

No usage reporting, external monitoring service or update client is included.

## Verification

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
```

Two optional Windows probes exercise real system interfaces with disposable fixtures.

```powershell
cargo run -p telemetry --example validate
cargo run -p telemetry --example lock_probe
```

The first compares its own counters and loopback listener to Windows and tests controls on its own children. The second creates a temporary file and a window, verifies both file and folder detection, then asks that window to close and checks the result.

## Components

The telemetry crate owns Windows sampling and operating-system actions. The state crate groups and orders rows and manages bounded live history. The UI crate renders visible rows and controls. The app crate supplies the Windows entry point and the embedded icon.

MIT licensed. See [LICENSE](LICENSE).
