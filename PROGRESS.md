# Progress

- Wrote the implementation plan. Verified Git, GitHub CLI and personal GitHub authentication.
- Started installation of missing build prerequisites from the official winget packages. Verification pending.
- Prerequisites verified. Created the public repository and deferred issues #1 through #7. Bootstrap window passed local format, Clippy, test and release gates.
- Processes window and worker running. The disposable validation probe matched PID, port, working set within 0.5 percent and CPU time within 0.016 seconds. Verified module and thread inspection, stale PID rejection and ending the probe child.
- Processes merged in #8 after both Windows checks. Added live, 24-hour and ten-day Performance views with uptime and hover readings.
- Performance merged in #9. Issues #10 to #13 cover per-process rates, folder limits and thermal sensors. The lock probe verified both file and folder ownership and release from a disposable window.
- Locks and Ports merged in #14. Verified successful lock release on the dedicated test window. Added an embedded application icon.
- Dark icon merged in #15. Opened all four pages plus inspector in a native demo rendering test at normal and minimum sizes. Fixed compact labels and verified clean release shutdown. Began the live stability check.
- Issue #16 resolved by #17. Release shutdown returned zero. Verified priority, affinity, efficiency toggling, failed tree preflight with a stale identity and child-first termination on isolated test processes. Verified live per-core, disk, network, GPU, VRAM and thermal-zone counter availability.
- Completed the 10-minute release run with all 41 samples responsive. Private memory stabilized near 123 MiB. Verified software rendering and ten icon sizes. All 12 tests passed. Main CI passed. Publication of the validation branch and tagging are paused for a repository privacy decision.
- Local developer iteration added pressure diagnostics, WSL and Docker previews, single-click selection, a process overview and explicit endpoint release. Verified the shortcut toggle and selection behavior in a private UI harness. The initial diagnostics build stayed responsive across a ten-minute run.
- TCP and UDP release probes refused stale requests and successfully rebound both sockets after closing their fixtures. Verified two simultaneous launches left one visible window, then restored that window from minimized on a third launch. Local format, Clippy, 29 tests and the release build passed. Publication is still paused for the repository privacy decision.
- Aligned the process, diagnostics, Docker, WSL and endpoint tables and softened dark theme text. Checked demo layouts in both themes and the live release on Locks & Ports. Formatting, Clippy with warnings denied, 31 tests and the release build passed locally.
- Resumed publication for v0.1.0. Prepared the Windows x64 binary with local build paths remapped and checked the release candidate for private path and credential markers.
- Added a CPU limit card to Settings that reads and sets the Windows maximum processor state. Windows CI passed formatting, Clippy, tests and the release build. An unchanged unelevated write succeeded through powercfg. The power probe and the live Settings page are still to be run on a machine that can link the release build.
