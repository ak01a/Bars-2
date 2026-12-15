# Bars 2.0 · Rust alpha 14

Private native Windows prototype. The app uses CPAL for audio and Windows APIs for the desktop UI and media sessions. It runs independently of Electron. Feature parity is still in progress.

## Build and run

Use Windows 11 x64 with stable Rust supporting edition 2024, Visual Studio C++ Build Tools and the Windows SDK. From PowerShell in this directory run

    cargo check --locked
    cargo test --locked
    cargo build --release --locked
    .\target\release\bars2.exe

Launch bars2.exe directly. The older pulse-loopback helper is not the app and is unnecessary here. Close the Electron version first to avoid overlapping widgets.

## Verify changes

Play audio through the default output, check that the visualization responds and falls back on silence, then change tracks and check the media display. Test resizing and restart persistence. Cargo tests alone do not verify desktop behavior.

The entry point is src/main.rs. Look in gallery.rs and catalog.rs for the widget browser, media.rs and artwork.rs for playback, and widgets.rs and system_widgets.rs for rendering. Keep Cargo.lock tracked. Do not commit target, local toolchains, logs or personal settings. Distribution rights have not been reviewed.

## Install the private Windows alpha

Download the setup executable from [Releases](https://github.com/ak01a/Bars-2/releases). Close Bars 2 before installing or upgrading. The unsigned setup installs per user, separately from Bars 1.7. Launch Bars 2 from Start. Remove it through Settings → Apps → Installed apps. Settings are retained.

## Rebuild setup

Run ./packaging/build.ps1 in PowerShell on Windows x64 with Rust, Cargo and .NET Framework 4.x installed. It runs locked release tests and builds the Rust executable, then compiles a per-user installer in target/release. The installer uses the .NET Framework C# compiler. Compare the SHA-256 digest with the one in the release notes before running a download.
