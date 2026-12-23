# Pulse

Pulse is a native Windows task manager built with stable Rust, Win32, Direct2D and DirectWrite. It runs as a normal user, samples on a worker thread about once a second and falls back to software drawing when hardware rendering is unavailable.

## Getting started

Download [pulse.exe for Windows x64](https://github.com/o-humeniuk/pulse-task-manager/releases/download/v0.1.0/pulse.exe) from the [v0.1.0 release](https://github.com/o-humeniuk/pulse-task-manager/releases/tag/v0.1.0). Save it in a writable folder and double-click it. The portable executable is unsigned. To verify the download, compare the output of `Get-FileHash .\pulse.exe -Algorithm SHA256` with the checksum published on the release page.

Press **Ctrl+D** for developer diagnostics. To try the sample data, close Pulse and run `.\pulse.exe --demo` from PowerShell.

### Building from source

Use a current stable x64 MSVC Rust toolchain, Visual Studio C++ Build Tools and a Windows SDK.

```powershell
cargo build --locked --release
cargo run --locked --release
```

For a synthetic process list suitable for screenshots, run `cargo run --locked --release -- --demo`. Demo mode skips live sampling and history writes. Process controls, file scans, DNS flushing and launching applications are disabled in this mode.

## Using Pulse

- **Processes** groups executables by name in Simple mode. Single-click a row to select it. Use Ctrl+click to add or remove rows and Shift+click to select a range. Press Delete to end the selected processes after a confirmation. A grouped row ends all its processes. If any selected process is protected, none are ended. Double-click or press Enter to inspect. Group appears for executables with multiple instances. Pro shows PIDs with children indented under their parents. Click the arrow of a parent to collapse its children, or use Left and Right on the selected row. Collapse all folds the whole tree. A collapsed row shows how many processes it hides, and Delete still ends only the row itself. Search looks inside collapsed branches. Sort a column with its heading. In Pro, the sort applies among siblings.
- **Search** with Ctrl+K. Enter a name or PID to filter processes. On the ports page, search endpoint information. Use `*` as a wildcard for the whole value: `java*` finds names that start with java and `80*` finds local ports that start with 80. Scroll the table with the mouse wheel or use the arrow and page keys.
- **Run New Task** accepts an application name or path. Press Enter to open it or Escape to cancel.
- **Performance** displays 60 live samples. Scroll for individual disks, network adapters, logical CPUs and available temperature sensors. Hover over a graph to inspect a reading. Temperature names come from Windows thermal zones. Their physical location depends on firmware.
- **Locks & Ports** lists TCP and UDP endpoints with local port filters, including `:80*` for local apps on ports such as 8080 or 8091. Double-click a row or press Enter for details. Ctrl, Shift and Delete work as on Processes and end the applications that own the selected endpoints. A second line under the process shows the main class or JAR of a Java application, or the Windows services the process runs. Search matches these names too. Java names come from the status file each JVM publishes in the temp folder of the current user. Command arguments are not kept. Export CSV creates a new file beside the application using the filtered rows. The Flush DNS command asks before clearing the system resolver cache.
- **File locks** accepts a local file or folder path. Release lock asks the selected app to close its windows. Save work if prompted and scan again. End process is a separate, destructive action.
- **Settings** switches the theme for the current session and sets the Windows CPU limit (maximum processor state of the active power plan) for plugged in and battery. Windows keeps that limit after Pulse closes.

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

## Developer diagnostics

Start with `pulse --dev` or press **Ctrl+D** in Pulse to toggle between Diagnostics and the previous page. A second launch restores the existing window and keeps its mode and page. To preview Docker and WSL without a running engine, close Pulse and use `pulse --demo --dev`. Select Docker or WSL and request a snapshot.

**Slowdowns** ranks processes using 15 or 60 one-second samples. Freeze holds the report while sampling continues. CPU avg and peak use the available samples for each process. Δ RAM is the change in working set during the selected interval. The table hides inaccessible processes by default unless they have a listening socket or match a search. Process histories stay in memory and are discarded on exit or PID reuse. Averages use available readings.

The pressure flags are troubleshooting hints. At least five samples are required. A condition must be present in at least half of the selected samples. The current thresholds are 85% CPU, 90% RAM or committed memory, and 20 ms transfer latency together with 70% disk activity. A reading of 100 pages in per second with 90% RAM usage triggers a paging hint. Hard faults can involve mapped files. A single spike or an increasing working set is insufficient evidence of a leak.

**Dev tools** filters known runtime, build, database, editor, shell, container and VM process names. The [Docker stats](https://docs.docker.com/reference/cli/docker/container/stats/) view uses a single on-demand local named-pipe sample from the standard Docker Desktop CLI. It ignores remote contexts. The WSL view shows readable host totals and can request the names of running distributions. VM readings can include shared workloads. No per-distribution attribution is inferred.

### Free a listener

1. In Locks & Ports, turn on **Listening only** and enter a local port such as `:3000`. Alternatively, click a port next to a process under Diagnostics.
2. Select **Stop app…**. Check the name, PID, protocol and local host. **Ask app to close** sends a normal close request to the app's windows. Save work if prompted.
3. For a headless server, prefer its normal shutdown command. **End process** is a separately confirmed fallback. It terminates the entire process, including other connections.
4. Review the refreshed socket list. Another binding or a supervisor that restarts the application can keep the port in use. Pulse checks the process creation time and exact binding before acting.

### Optional local developer probes

```powershell
cargo run --release -p state --example timing
cargo run -p telemetry --example port_probe
```

The first reports aggregate readings without individual executable names or PIDs. The second verifies close and end requests on disposable test windows and confirms that both test sockets can be rebound.

## Components

The telemetry crate owns Windows sampling and operating-system actions. The state crate groups and orders rows and manages bounded live history. The UI crate renders visible rows and controls. The app crate supplies the Windows entry point and the embedded icon.

MIT licensed. See [LICENSE](LICENSE).
