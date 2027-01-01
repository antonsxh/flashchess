<p align="center"><img src="assets/icon.svg" width="112" height="112" alt="flashchess logo: a knight with a lightning bolt as its mane"></p>

<h1 align="center">flashchess</h1>

<p align="center">Understand your chess games – with Stockfish, entirely on your own computer.<br>
Native desktop app for Linux, Windows and macOS, written in Rust with <a href="https://gpui.rs">GPUI 0.3.0</a>.</p>

<p align="center">
<a href="https://github.com/antonsxh/flashchess/releases/latest"><img src="https://img.shields.io/github/v/release/antonsxh/flashchess?label=Download&color=f5b82e" alt="Latest version"></a>
<a href="https://github.com/antonsxh/flashchess/actions/workflows/ci.yml"><img src="https://github.com/antonsxh/flashchess/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
</p>

<p align="center">English · <a href="README.de.md">Deutsch</a></p>

![Game report in flashchess](docs/screenshot.png)

## Features

- **Get your games:** Chess.com or Lichess name, Lichess link, PGN (file, clipboard, drag and drop, many at once), FEN
- **Quick start:** a short introduction takes you from your username to the first review
- **Game review:** eleven move classes, accuracy, estimated playing strength, phases, evaluation graph, coach texts, "Retry mistakes", and a button that takes you to the next key moment
- **Analysis board:** live engine with up to five lines, threat display, try out variations, opening explorer
- **Training:** 4,901 puzzles by theme with their own rating, daily puzzle, your own mistakes, Woodpecker sets, opening trainer with spaced repetition
- **Play:** eight bots from 400 to full Stockfish strength
- **Statistics, tools, export:** profile across all games, board editor, chess clock, Elo calculator; export as PGN, PNG and GIF
- English and German, light and dark, five boards, three piece sets

flashchess only uses the network when you press a button: to load games, and once if Stockfish is missing.

## Install

All packages are under [Releases](https://github.com/antonsxh/flashchess/releases/latest) and include Stockfish 19.

| System | Package |
| --- | --- |
| Debian 13, Ubuntu 24.04 and later | `sudo apt install ./flashchess_*.deb` |
| Fedora | `sudo dnf install ./flashchess-*.rpm` |
| Arch Linux | `sudo pacman -U flashchess-*.pkg.tar.zst` |
| Other Linux (glibc 2.39 or later) | `.AppImage` or `.tar.gz` |
| Windows 10/11 | `windows-x86_64.zip` |
| macOS 11 and later | `macos-aarch64.zip` (Apple silicon) or `macos-x86_64.zip` (Intel) |

Windows and macOS show a warning on first start because the programs are not signed with a paid certificate.

**NixOS and Nix:** try it with `nix run github:antonsxh/flashchess`. To install it permanently in a flake configuration:

```nix
{
  inputs.flashchess.url = "github:antonsxh/flashchess";

  # in your system's modules:
  environment.systemPackages = [
    inputs.flashchess.packages.${pkgs.stdenv.hostPlatform.system}.default
  ];
}
```

## Development

```sh
cargo run                # start the app
cargo test --workspace   # tests without an engine
cargo xtask engine       # download the official Stockfish 19 to dist/engine (pinned checksum)
FLASHCHESS_STOCKFISH=$PWD/dist/engine/linux-x86_64/stockfish cargo test -p flashchess-core
cargo xtask package      # finished package including Stockfish in dist/
cargo xtask linux-packages  # turns it into .deb, .rpm, Arch package and AppImage (needs patchelf, mksquashfs)
cargo run -- --self-test    # opens the window, analyses a game, exits with 0
```

Building on Linux needs the development packages of ALSA, Fontconfig, FreeType, xkbcommon, Wayland and XCB.
On Debian/Ubuntu:

```sh
sudo apt install libasound2-dev libfontconfig-dev libfreetype-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev
```

With Nix, `nix develop` is enough. Windows needs the MSVC build tools, macOS needs Xcode (for the Metal compiler).

| Folder | Contents |
| --- | --- |
| `crates/core` | games, UCI, review, coach, openings, puzzles, statistics, export – without a user interface |
| `crates/app` | user interface in GPUI |
| `packaging`, `nix` | Linux packages, flake |
| `xtask` | download the engine, generate puzzle set and icons, build packages |
| `docs/` | [How Chessigma's features are implemented](docs/FEATURES.md) |

### Releasing a new version

1. Bump the version in `Cargo.toml`, rename "Unreleased" in `CHANGELOG.md` to the new version, push to `main`.
2. Optionally start the "Release" workflow by hand: a dress rehearsal without publishing that warms up the cache.
3. `git tag vX.Y.Z && git push origin vX.Y.Z`. It is only published if tests, packages and trial installations succeed on all systems.

## Licence

GPL-3.0-or-later, see [LICENSE](LICENSE). Third-party components are listed in [THIRD-PARTY.md](THIRD-PARTY.md).
flashchess is not affiliated with Chess.com, Lichess or Chessigma.
