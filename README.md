# Phase

A native Windows Rust Discord Rich Presence editor with a MeGUI liquid-glass workspace.

## Download

Open [Actions](https://github.com/taithedev/Phase/actions/workflows/build.yml), select the latest successful Windows build, and download **Phase-Windows-x64**. Extract the ZIP and launch Phase.exe. No installer or Electron is required.

## Getting started

1. Open the Discord desktop application and enable activity sharing in Discord's activity privacy settings.
2. Create a Discord application at https://discord.com/developers/applications and copy its **Application ID** (not a token).
3. In Phase, paste that ID on Overview or Custom presence.
4. Enable sharing, then Save & apply. Phase starts paused on a new installation.
5. For IDE activity, open Visual Studio 2022 or 2026; the corresponding preset is selected when Phase detects the editor. Enable solution-name sharing if desired.

## What you can customize

- Manual activity details, state, elapsed time, large/small image assets and up to two HTTPS buttons.
- Separate Visual Studio 2022 and 2026 templates and optional application IDs.
- Templates: `{editor}`, `{project}`, `{activity}`, and `{title}`.
- Optional solution-name and full window-title sharing; both are disabled by default on a new installation.
- Liquid glass, graphite, frost and MeGUI appearance customization.
- Pause sharing immediately; save/revert changes; automatically retry Discord desktop connections.

Phase uses local Windows process/window detection (no source-file scanning, Discord user token, or cloud backend). Version detection uses the IDE installation path or window title. Solution names and debugging/build activity are inferred only when the window title exposes them; no reliable active-file tracking or extension-based activity is included. Unknown IDE versions use the 2022 template as a fallback. When the editor closes, Phase restores the manual activity. The application name shown by Discord corresponds to the configured Discord application, not arbitrary text set by Phase. Image asset keys must exist in that application.

## Build

Windows x64; Rust, CMake, a C++17 compiler, OpenGL 3.3 and the [MeGUI Rust dependency](https://github.com/taithedev/MeGUI/tree/rust).

```powershell
cargo test
cargo build --release
```

The Windows workflow runs tests, builds the release, checks the executable with its noninteractive self-test, then uploads Phase.exe. The executable is unsigned. The first compile downloads dependencies.

Settings are stored locally in the account's config directory under Phase/settings.json.
