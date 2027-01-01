
## Installation

| System | Datei | Installieren |
| --- | --- | --- |
| Debian 13, Ubuntu 24.04 und neuer | `.deb` | `sudo apt install ./flashchess_*.deb` |
| Fedora | `.rpm` | `sudo dnf install ./flashchess-*.rpm` |
| Arch Linux | `.pkg.tar.zst` | `sudo pacman -U flashchess-*.pkg.tar.zst` |
| NixOS, Nix | Flake | `nix run github:antonsxh/flashchess/@TAG@` |
| anderes Linux (ab glibc 2.39) | `.AppImage` oder `.tar.gz` | ausführbar machen und starten, bzw. entpacken und `./install.sh` |
| Windows 10/11 | `windows-x86_64.zip` | entpacken, `flashchess.exe` starten |
| macOS, Apple-Chip | `macos-aarch64.zip` | entpacken, `flashchess.app` in „Programme“ ziehen |
| macOS, Intel | `macos-x86_64.zip` | wie oben |

Stockfish 19 liegt allen Paketen bei. Windows und macOS warnen beim ersten Start, weil die Programme nicht mit einem gekauften Zertifikat signiert sind:
Windows über „Weitere Informationen“ → „Trotzdem ausführen“, macOS unter Systemeinstellungen → Datenschutz & Sicherheit → „Dennoch öffnen“.

Herkunft prüfen: `gh attestation verify <Datei> --repo antonsxh/flashchess`. Prüfsummen stehen in `SHA256SUMS`.
