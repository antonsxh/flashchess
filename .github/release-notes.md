
## Installation

| System | File | Install |
| --- | --- | --- |
| Debian 13, Ubuntu 24.04 and later | `.deb` | `sudo apt install ./flashchess_*.deb` |
| Fedora | `.rpm` | `sudo dnf install ./flashchess-*.rpm` |
| Arch Linux | `.pkg.tar.zst` | `sudo pacman -U flashchess-*.pkg.tar.zst` |
| NixOS, Nix | Flake | `nix run github:antonsxh/flashchess/@TAG@` |
| Other Linux (glibc 2.39 or later) | `.AppImage` or `.tar.gz` | make it executable and start it, or unpack and run `./install.sh` |
| Windows 10/11 | `windows-x86_64.zip` | unpack, start `flashchess.exe` |
| macOS, Apple silicon | `macos-aarch64.zip` | unpack, drag `flashchess.app` to Applications |
| macOS, Intel | `macos-x86_64.zip` | same as above |

All packages include Stockfish 19. Windows and macOS show a warning on first start because the programs are not signed with a paid certificate:
on Windows choose "More info" → "Run anyway", on macOS go to System Settings → Privacy & Security → "Open Anyway".

Verify the origin: `gh attestation verify <file> --repo antonsxh/flashchess`. Checksums are in `SHA256SUMS`.
