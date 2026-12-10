<p align="center">
  <img src="docs/brand/karmapdf-mark.svg" width="120" height="120" alt="KarmaPDF mark: a navy page with a K">
</p>

<h1 align="center">KarmaPDF</h1>

<p align="center">
  <b>A native PDF workbench for the print shop, prepared for INK&amp;CO.</b><br>
  Adjust page sizes, step and repeat, shuffle, join, trim and shift, tile, and impose pages by hand.<br>
  Windows x64, Arabic and 44 other languages, no account, no telemetry.
</p>

<p align="center">
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-1f2a44?style=flat-square">
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-b7410e?style=flat-square">
  <img alt="Windows x64" src="https://img.shields.io/badge/runs%20on-Windows%20x64-1f2a44?style=flat-square">
  <img alt="No account, no telemetry" src="https://img.shields.io/badge/no%20account-no%20telemetry-b7410e?style=flat-square">
</p>

<p align="center">
  <a href="https://github.com/dr-crypto0/karmaPDF/releases/latest">Download</a> ·
  <a href="#what-karmapdf-adds">What it adds</a> ·
  <a href="#privacy-and-network">Privacy</a> ·
  <a href="#install-on-windows">Install</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="#automate-and-script">Automate</a> ·
  <a href="#license-and-attribution">License</a>
</p>

## What KarmaPDF is

KarmaPDF is a desktop PDF workbench for a small print shop: one window that opens a
customer PDF, fixes the page geometry, imposes it, and prints it, without sending the
file anywhere.

It is a fork of **[PdfCraft](https://github.com/storytold/pdfcraft)** (Apache-2.0 / MIT)
that keeps the upstream engine and replaces the branding, the update source and the
start screen with INK&CO's. On top of that it adds the page-production tools that a
shop coming from Adobe Acrobat 9 and **Quite Imposing Plus** reaches for every day.

The interface ships in Arabic (right-to-left) and 44 other languages, and the whole app
works offline.

## What KarmaPDF adds

Every tool below is in the UI under **Edit ▸ Pages**, has an undo step, produces vector
PDF (no rasterisation), and is also a CLI tool with a JSON schema.

| Tool | What it does | Quite Imposing counterpart |
| --- | --- | --- |
| **Adjust page sizes** | Resize every page to a target size or percentage. Fit (proportional), fill (stretch width and height), or no scale (pad/crop). Rotate when it fits better. Optional margins, custom sizes in mm/cm/in/pt, A4/A3/A5/Letter/Legal presets, page ranges. | Adjust Page Sizes |
| **Step and repeat** | Fill a sheet with copies of each page at 100%, with columns, rows, gaps, margin; centre the copies, crop the sheet to them, or draw cut marks. | Step and Repeat |
| **Shuffle even/odd** | Put odd pages before even pages for one-sided duplex work, reverse the even pages, or turn even pages 180° to fix a back side. | Shuffle Even/Odd Pages |
| **Join two pages** | Place two pages side by side on one sheet at their own sizes, top aligned, no scaling. | Join Two Pages |
| **Trim and shift** | Trim an edge, add space, put pages on one size, or move the artwork: the page is redrawn so a trim cannot uncover what the old crop hid. | Trim And Shift |
| **Tile** | Cut an oversized page into press-sized sheets with overlap, in reading order. | Tile |
| **Manual imposition** | Place pages from the document anywhere on a sheet, in drawing order, in mm/cm/in/pt, keeping the sheet's own art and every page vector. | Manual Imposition |
| **Imposition patterns** | Multiple pages per sheet (n-up), booklet (saddle-stitch order), and poster split across sheets, on a chosen paper with margins and gutter. | n-Up, Booklet |

## The rest of the workbench

The upstream engine also brings reading, searching, text and image editing, annotations,
comments, forms (AcroForm and XFA), layers, attachments, document properties, redaction,
signing and signature checking, OCR with a review screen, compare, compression, and
printing. KarmaPDF keeps all of it.

## Privacy and network

- **No telemetry.** No analytics, no usage statistics, no crash reporting, no ads, no
  account, and no cloud processing (the optional AI provider field is empty by default).
  No code in this repository contacts a server to say the app was opened.
- **Your files stay on your machine.** Opening, editing, imposing, saving and printing
  are local. OCR runs locally.
- **The only outbound request the app can make by itself is the update check**, and it
  does not run at startup: the startup check is compiled out
  (`crates/ui-egui/src/platform/updates.rs`, `CHECK_AT_START = false`) and the preference
  row is gone. **Help ▸ Check for updates** asks `api.github.com` for the latest release
  of `dr-crypto0/karmaPDF` only when you choose it, then opens this repository's releases
  page for the download.
- **Printing** goes through the operating system's print stack (Windows spooler,
  CUPS on Unix); it talks to the printer, not to a website.
- **The MCP server and the UI control channel are opt-in and local.** The MCP server
  speaks over stdin/stdout. The control channel binds to loopback (`--control <PORT>`) and
  authenticates with an owner-only token file.
- **Logs are local**: `%APPDATA%\KarmaPDF\data\logs\`.

How that is kept true: `cargo xtask netcheck` walks `Cargo.lock` and fails when a
socket-capable dependency (HTTP client, TLS stack, async runtime) becomes reachable from
the batch path (`karmapdf-cli` → `pdfcraft-automation` → `pdfcraft-engine`) that the
reviewed baseline `xtask/baselines/network-crates.json` does not list. The baseline has 14
reviewed pairs — the update crate (`ureq`, used only by the manual check) and the print
backend (`winprint`/`reqwest`, the platform printer API). Anything new fails the gate.

## Install on Windows

Download from [Releases](https://github.com/dr-crypto0/karmaPDF/releases/latest):

- **`karmapdf-1.0.0-windows-x64.msi`** — the installer. Requires Windows 10 or 11 on
  x64. It offers *Only for me* (no administrator permission; installs under
  `%LOCALAPPDATA%\Programs\INK&CO\KarmaPDF`) or *Everyone* (asks for an administrator;
  installs under `Program Files\INK&CO\KarmaPDF`). It creates Start menu and desktop
  shortcuts and registers *Edit with KarmaPDF* and *Combine files in KarmaPDF*.
- **`karmapdf-1.0.0-windows-x64-portable.zip`** — unzip anywhere and run
  `karmapdf.exe`. No install, no registry writes.

The installer is not code-signed, so Windows SmartScreen may ask once: choose
*More info* and *Run anyway*.

Upgrading from PdfCraft 0.23.x removes the old product and keeps the documents and
settings; KarmaPDF reads settings from `%APPDATA%\KarmaPDF`, and an existing
`%APPDATA%\PdfCraft` folder can be copied to it. Uninstall from *Settings ▸ Apps*.

## Build from source

Requirements: Rust **1.95** or newer with the MSVC toolchain, Windows 10/11 SDK, and Git.
Only the Windows x64 build is packaged here.

```sh
git clone https://github.com/dr-crypto0/karmaPDF
cd karmaPDF

# UI translations live in a separate checkout; without it the build has English only.
git clone https://github.com/storytold/craft-i18n ../craft-i18n
export CRAFT_I18N_DIR=../craft-i18n          # PowerShell: $env:CRAFT_I18N_DIR = "..\craft-i18n"

cargo build --release -p pdfcraft            # target/release/karmapdf.exe
cargo build --release -p karmapdf-cli        # target/release/karmapdf-cli.exe
```

Packaging (builds, stages, writes the MSI and the portable zip into `dist/release/`):

```powershell
powershell -ExecutionPolicy Bypass -File packaging/windows/package.ps1 -Arch x64
```

Checks for the crates you touched:

```sh
cargo fmt --check
cargo clippy -p pdfcraft-organize -p pdfcraft-automation -- -D warnings
cargo test -p pdfcraft-organize -p pdfcraft-automation
cargo xtask parity      # every shipped feature cites a test
cargo xtask netcheck    # no unreviewed socket-capable dependency
```

## Automate and script

`karmapdf-cli` exposes every tool the UI has, with the same undo semantics:

```sh
karmapdf-cli tools                                  # every tool and its JSON Schema
karmapdf-cli run page_resize doc=1 width=210 height=297 units=mm mode=proportional
karmapdf-cli run page_repeat doc=1 columns=3 rows=3 sheet_width=320 sheet_height=450 gap=4 marks=true
karmapdf-cli run page_shuffle doc=1 mode=odds_first reverse_evens=true
karmapdf-cli run page_trim doc=1 edge=left trim=5 units=mm
karmapdf-cli run page_tile doc=1 sheet_width=210 sheet_height=297 overlap=10
karmapdf-cli run doc_impose doc=1 sheet=1 placements='[{"page":2,"x":10,"y":10,"scale":0.5}]'
```

`karmapdf-cli mcp` serves the same table to an AI agent over stdin/stdout; it is opt-in
and opens no port. `--root` confines every file it may read or write.

## License and attribution

KarmaPDF is distributed under **MIT OR Apache-2.0**, the same terms as PdfCraft. It is a
modified fork of [PdfCraft](https://github.com/storytold/pdfcraft) by ArtCraft:
the engine, most of the UI, the crates and the documentation are theirs, and the
modification is stated in [NOTICE](NOTICE). Upstream copyright notices and licence
files are kept (`LICENSE-APACHE`, `LICENSE-MIT`, `LICENSE-document.txt`, and the font and
asset notices beside them).

The KarmaPDF name, the K mark and INK&CO's identity belong to INK&CO. Neither ArtCraft
nor PdfCraft endorses this build.

## Status

KarmaPDF **1.0.0** ships the eight print tools above, the Arabic UI, the INK&CO identity
and an update source pointed at this repository. Known gaps against Quite Imposing Plus:
bleed definitions, registered trim marks, ticket/registration marks, and recorded
sequences (macros). Reports and feature requests: [issues](https://github.com/dr-crypto0/karmaPDF/issues).
