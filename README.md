# Phase

A Windows-native Rust application for custom Discord Rich Presence, built with [MeGUI](https://github.com/taithedev/MeGUI/tree/rust).

## Features

- Custom details, state, image asset and HTTPS link button
- Auto-detection of Visual Studio 2022 and 2026
- Optional project detection from Visual Studio window titles
- Privacy controls for project names and full window titles
- Persistent JSON settings, automatic Discord reconnect, live status
- MeGUI liquid glass themes and appearance controls

## Build

Requires Rust, CMake, a C++17 compiler, and the MeGUI native build dependencies.

```powershell
cargo build --release
```

Download the executable from the **Actions** tab after a successful Windows build.

Create an application at https://discord.com/developers/applications and paste its application ID into Phase. Discord's desktop client must be running.

**Limitations:** Visual Studio window titles are not a reliable source for the active document, language, build/debug state, or even project name in all cases. A Visual Studio extension is needed for reliable active-file integration. Phase does not access source code. Phoenix/multi-account support is not yet implemented.

The executable is unsigned. The first build needs access to the MeGUI Rust dependency and its native GLFW dependency.
