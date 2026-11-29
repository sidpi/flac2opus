FLAC -> Opus
============

Portable batch converter for FLAC libraries. No installer, no admin rights and
no Visual C++ Redistributable needed: just unzip and double-click flac2opus.exe.

Contents
--------
  flac2opus.exe            the app
  opusenc.exe              the official Opus encoder (opus-tools 0.2), bundled
  opusenc-LICENSE.txt      opus-tools license (BSD-3-Clause)
  LICENSE.txt              the app's MIT license
  README.txt               this file

Requirements
------------
  Windows 10 or 11, 64-bit.

Using it
--------
  1. Double-click flac2opus.exe.
  2. Add Files or Add Folder (or drag FLAC files/folders onto the window).
  3. Pick an output folder in the right-hand panel, or switch OUTPUT to
     "Beside source" to write next to the original files.
  4. Press Start Encoding.

Source FLAC files are never modified or deleted. Each track is written to
<name>.opus.tmp first and only renamed to <name>.opus after opusenc exits
successfully, so an interrupted run cannot leave a half-written file behind.
Cancel stops the pool and removes the partial files.

Setting             Default
-----------------   ---------------------------------------------------------
Bitrate             160 kbps (presets 96 / 128 / 160 / 192 / 256, or 6-510)
Bitrate mode        VBR (also CVBR and CBR)
Complexity          10 (0-10; lower is faster, 10 spends the most CPU)
Workers             one less than your CPU count
Preserve structure  on (mirrors the source folder tree into the output folder)
Skip existing       on (Replace, or Rename to "Song (1).opus")
Keep album art      on (turn off to pass --discard-pictures)

Failed rows show the opusenc error text on hover or click, with a Retry Failed
button in the details strip.

Settings are remembered in
  %APPDATA%\flac2opus\Flac2Opus\config\settings.json
Delete that file to return to the defaults.

Moving and removing
-------------------
The whole folder is self-contained: copy it anywhere, including a USB stick.
To uninstall, delete the folder (and the settings file above if you want a
clean slate).

Licenses
--------
The app is MIT-licensed; see LICENSE.txt. opus-tools / opusenc is
BSD-3-Clause, (C) 2008-2018 Xiph.Org Foundation; its license ships as
opusenc-LICENSE.txt. Rust dependencies keep their own licenses; see the
project repository.
