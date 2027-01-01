<p align="center"><img src="assets/icon.svg" width="112" height="112" alt="flashchess-Logo: Springer mit Blitz als Mähne"></p>

<h1 align="center">flashchess</h1>

<p align="center">Schachpartien verstehen – mit Stockfish, vollständig auf dem eigenen Rechner.<br>
Native Desktop-App für Linux, Windows und macOS, geschrieben in Rust mit <a href="https://gpui.rs">GPUI 0.3.0</a>.</p>

<p align="center">
<a href="https://github.com/antonsxh/flashchess/releases/latest"><img src="https://img.shields.io/github/v/release/antonsxh/flashchess?label=Download&color=f5b82e" alt="Neueste Version"></a>
<a href="https://github.com/antonsxh/flashchess/actions/workflows/ci.yml"><img src="https://github.com/antonsxh/flashchess/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
</p>

<p align="center"><a href="README.md">English</a> · Deutsch</p>

![Partie-Bericht in flashchess](docs/screenshot.png)

## Was die App kann

- **Partien holen:** Chess.com- oder Lichess-Name, Lichess-Link, PGN (Datei, Zwischenablage, Ziehen und Ablegen, auch viele auf einmal), FEN
- **Schneller Einstieg:** eine kurze Einführung führt vom Benutzernamen direkt zum ersten Review
- **Partie-Review:** elf Zugklassen, Genauigkeit, geschätzte Spielstärke, Phasen, Verlaufsgraph, Coach-Texte, „Fehler wiederholen“ und ein Button, der zum nächsten Schlüsselmoment springt
- **Analysebrett:** Live-Engine mit bis zu fünf Varianten, Drohungsanzeige, Varianten ausprobieren, Eröffnungs-Explorer
- **Training:** 4.901 Aufgaben nach Motiven mit eigener Wertung, Tagesaufgabe, eigene Fehler, Woodpecker-Sätze, Eröffnungstrainer mit Wiederholungen
- **Spielen:** acht Bots von 400 bis zur vollen Stockfish-Stärke
- **Statistik, Werkzeuge, Export:** Profil über alle Partien, Brett-Editor, Schachuhr, Elo-Rechner; Export als PGN, PNG und GIF
- Deutsch und Englisch, hell und dunkel, fünf Bretter, drei Figurensätze

Netzwerk nutzt flashchess nur auf Knopfdruck: beim Laden von Partien und einmalig, falls Stockfish fehlt.

## Installieren

Alle Pakete liegen unter [Releases](https://github.com/antonsxh/flashchess/releases/latest), Stockfish 19 ist jeweils dabei.

| System | Paket |
| --- | --- |
| Debian 13, Ubuntu 24.04 und neuer | `sudo apt install ./flashchess_*.deb` |
| Fedora | `sudo dnf install ./flashchess-*.rpm` |
| Arch Linux | `sudo pacman -U flashchess-*.pkg.tar.zst` |
| anderes Linux (ab glibc 2.39) | `.AppImage` oder `.tar.gz` |
| Windows 10/11 | `windows-x86_64.zip` |
| macOS 11 und neuer | `macos-aarch64.zip` (Apple-Chip) oder `macos-x86_64.zip` (Intel) |

Windows und macOS warnen beim ersten Start, weil die Programme nicht mit einem gekauften Zertifikat signiert sind.

**NixOS und Nix:** ausprobieren mit `nix run github:antonsxh/flashchess`. Dauerhaft in einer Flake-Konfiguration:

```nix
{
  inputs.flashchess.url = "github:antonsxh/flashchess";

  # in den Modulen des Systems:
  environment.systemPackages = [
    inputs.flashchess.packages.${pkgs.stdenv.hostPlatform.system}.default
  ];
}
```

## Entwickeln

```sh
cargo run                # App starten
cargo test --workspace   # Tests ohne Engine
cargo xtask engine       # offizielles Stockfish 19 nach dist/engine laden (Prüfsumme fest hinterlegt)
FLASHCHESS_STOCKFISH=$PWD/dist/engine/linux-x86_64/stockfish cargo test -p flashchess-core
cargo xtask package      # fertiges Paket samt Stockfish unter dist/
cargo xtask linux-packages  # daraus .deb, .rpm, Arch-Paket und AppImage (braucht patchelf, mksquashfs)
cargo run -- --self-test    # öffnet das Fenster, analysiert eine Partie, beendet sich mit 0
```

Linux braucht zum Bauen die Entwicklungspakete von ALSA, Fontconfig, FreeType, xkbcommon, Wayland und XCB.
Unter Debian/Ubuntu:

```sh
sudo apt install libasound2-dev libfontconfig-dev libfreetype-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev
```

Mit Nix reicht `nix develop`. Windows braucht die MSVC-Buildtools, macOS Xcode (für den Metal-Compiler).

| Ordner | Inhalt |
| --- | --- |
| `crates/core` | Partien, UCI, Review, Coach, Eröffnungen, Aufgaben, Statistik, Export – ohne Oberfläche |
| `crates/app` | Oberfläche in GPUI |
| `packaging`, `nix` | Linux-Pakete, Flake |
| `xtask` | Engine laden, Aufgabensatz und Icons erzeugen, Pakete bauen |
| `docs/` | [Umsetzung der Chessigma-Funktionen](docs/FEATURES.md) (englisch) |

### Neue Version veröffentlichen

1. Version in `Cargo.toml` erhöhen, „Unreleased“ in `CHANGELOG.md` in die neue Version umbenennen, auf `main` pushen.
2. Optional den Workflow „Release“ von Hand starten: Generalprobe ohne Veröffentlichung, wärmt den Cache auf.
3. `git tag vX.Y.Z && git push origin vX.Y.Z`. Veröffentlicht wird nur, wenn Tests, Pakete und Probeinstallationen auf allen Systemen klappen.

## Lizenz

GPL-3.0-or-later, siehe [LICENSE](LICENSE). Fremde Bestandteile stehen in [THIRD-PARTY.md](THIRD-PARTY.md).
flashchess ist nicht mit Chess.com, Lichess oder Chessigma verbunden.
