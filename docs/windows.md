# Native Windows preview

Build with `powershell -ExecutionPolicy Bypass -File scripts/build-app.ps1`, then launch with
`powershell -ExecutionPolicy Bypass -File scripts/start-trial-windows.ps1`.
Requirements: stable MSVC Rust, Microsoft C++ Build Tools (Desktop development with C++), Node.js, Git, WebView2.
The app is `dist/windows/Holt.exe`; keep its `bin` directory beside it. WSL is not used.

The trial has separate state in `trial/windows-state` and a paused example project in `trial/windows-demo`.
Starting it makes no model requests. `scripts/start-trial-windows.ps1 -Stop` pauses and stops this trial.
`holt foreman install` starts an owner background process on Windows; login autostart is not installed.

CLI discovery uses the current Windows PATH and supports executable, npm batch, and PowerShell shims.
Windows profile and application-data directories are preserved for the workers' own CLI logins. Secrets in
arbitrary environment variables are still excluded from workers. Add installed providers through Models;
credentials remain in their CLI stores. Custom API keys use Windows Credential Manager. Adapter and cloud
commands receive arguments directly, rather than interpolating them into a shell. Explicit project checks
and terminal commands use PowerShell; review Unix-only project commands before running them on Windows.

Local API traffic uses an owner-only, local-machine named pipe. Process recovery uses Windows creation
times to avoid signalling a reused PID. Stopping a worker terminates its process tree. Generated skill
directories use symlinks when available, with directory junctions as the non-administrator fallback.

The native tray and main window are included. Windows desktop notifications, login autostart, signed
installers/updates, and physical-device acceptance are outside this local preview. CLI/provider availability
and Windows support remain properties of those tools. Deploying and live paid model runs require their
normal user setup and are not performed by the launcher.
