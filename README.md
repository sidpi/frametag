<p align="center">
  <img src="assets/frametag.png" alt="FrameTag logo" width="128" height="128" />
</p>

<h1 align="center">FrameTag</h1>

<p align="center">
  Edit the metadata stored inside your video files — title, artist, album, comment, genre and year — from a native desktop window.
</p>

<p align="center">
  <a href="https://github.com/sidpi/frametag/actions/workflows/portable.yml"><img src="https://github.com/sidpi/frametag/actions/workflows/portable.yml/badge.svg" alt="Portable zip" /></a>
  <a href="https://github.com/sidpi/frametag/releases"><img src="https://img.shields.io/github/v/release/sidpi/frametag" alt="GitHub Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="License: MIT" /></a>
  <a href="#download"><img src="https://img.shields.io/badge/Platform-Windows%20x64-0078D6" alt="Platform: Windows x64" /></a>
  <a href="#build-from-source"><img src="https://img.shields.io/badge/Rust-2024-B7410E?logo=rust&logoColor=white" alt="Rust 2024" /></a>
</p>

FrameTag is a small Windows desktop app written in Rust. It reads the existing tags with FFprobe, shows the file's format, duration and streams, and writes your edits back into the file. Edits run through an embedded [Rune](https://github.com/rune-rs/rune) script, and the FFmpeg and FFprobe binaries needed for any container are bundled with the portable download or fetched on demand.

## Features

- Edit Title, Artist, Album, Comment, Genre and Year in one place
- Works with any container FFmpeg supports — MP4, MKV, MOV, AVI, WEBM, MP3 and more
- Native file picker, or paste a path directly
- Liquid Glass interface built on [Glassloom](https://github.com/cloakyard/glassloom) (GPUI)
- Live progress bar for FFmpeg downloads and remuxing
- Built-in auto-updater: checks GitHub Releases on launch and offers one-click updates of `frametag.exe` and docs while keeping existing FFmpeg/FFprobe binaries
- Scripted edits: the write step is a Rune script (`scripts/apply.rn`) calling the native `video` module
- No installer: unzip the portable build and run

## Download

Grab the latest `frametag-portable-windows-x64.zip` from the Releases page. Unzip it and double-click `frametag.exe`.

The portable folder contains:

| File | Purpose |
| --- | --- |
| `frametag.exe` | The app |
| `ffmpeg.exe`, `ffprobe.exe` | Bundled binaries used for reading and rewriting tags |
| `README.md`, `LICENSE` | Documentation |

## Usage

1. Click **Choose file…** or paste a video path into the field.
2. Click **Read metadata** to load the current tags and file details.
3. Edit the fields you want to change.
4. Click **Save changes**. The progress bar under the button shows the write progress.

Saving replaces the original file safely: for MP4-family files the tags are written in place with `mp4ameta`; for every other format FFmpeg remuxes the streams into a temporary file, then swaps it in — the original is restored if anything fails.

## How it works

| Piece | What it does |
| --- | --- |
| `src/app.rs` | GPUI window, Glassloom panels, fields, progress bar |
| `src/rune_host.rs` | Runs the Rune script with the native `video` module |
| `src/video.rs` | FFprobe parsing, tag writing, progress reporting |
| `scripts/apply.rn` | The edit script: `video::set_tags(path, tags)` |
| `DESIGN.md` | UI design system |

A script can also drive edits on its own:

```rune
pub fn apply(path, tags) {
    video::set_tags(path, tags);
}
```

## Build from source

Requirements: Windows, Rust (stable, MSVC host) and the Visual Studio C++ build tools.

```sh
cargo build --release
cargo run
```

## Releases workflow

Every push to `main` or `master` builds both the full `frametag-portable-windows-x64.zip` bundle and the lightweight `frametag-update-windows-x64.zip` archive (`frametag.exe`, `README.md`, and `LICENSE`) on GitHub Actions, then publishes a GitHub Release whose tag is the next version (`v0.1.<run number>`). See `.github/workflows/portable.yml`.

## License

MIT — see [LICENSE](LICENSE).
