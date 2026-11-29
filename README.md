# FLAC2Opus

Portable Windows desktop app for batch-converting FLAC libraries to Opus. It wraps the official `opusenc` encoder in a native GPUI interface with a queue, per-track status and no installer.

## Features

- Add files or folders, or drag and drop them onto the window
- Mirrors the source folder tree into the output folder (optional)
- VBR, CVBR and CBR, with bitrate presets from 96 to 256 kbps
- Keeps album art, or passes `--discard-pictures`
- Skips existing files, replaces them, or renames duplicates
- Parallel workers, cancellation and retry for failed tracks
- Writes `<name>.opus.tmp` then renames it, so interrupted runs leave no partial files
- Source FLAC files are never modified or deleted
- Settings persist in `%APPDATA%\flac2opus\Flac2Opus\config\settings.json`

## Download

Grab `FLAC2Opus-<version>-windows-x64.zip` from the [releases page](https://github.com/sidpi/flac2opus/releases), unzip it anywhere and run `flac2opus.exe`. `opusenc.exe` is bundled, and the app links the C runtime statically, so it needs no Visual C++ Redistributable.

Requires Windows 10 or 11, 64-bit.

## Build from source

Requires Rust stable with the `x86_64-pc-windows-msvc` target and the MSVC build tools.

```powershell
cargo build --release
```

The app looks for `opusenc.exe` next to itself first, then on `PATH`, then in the winget install location. To build the portable zip with the encoder included:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package.ps1 -OpusEnc C:\path\to\opusenc.exe
```

The archive is written to `dist\FLAC2Opus-<version>-windows-x64.zip`.

## Releases

Pushing a `v*` tag runs [`.github/workflows/release.yml`](.github/workflows/release.yml), which downloads opus-tools 0.2, builds the portable zip and attaches it to a GitHub release:

```powershell
git tag -a v0.1.0 -m "v0.1.0"
git push origin v0.1.0
```

The tag must point at a commit that contains the workflow, so create and push the initial commit before tagging.

## License

[MIT](LICENSE). The bundled `opusenc.exe` is part of opus-tools and is distributed under the BSD-3-Clause license; its license ships with the app as `opusenc-LICENSE.txt`.
