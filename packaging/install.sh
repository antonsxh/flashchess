#!/bin/sh
# Installiert flashchess für den aktuellen Benutzer.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
base=${XDG_DATA_HOME:-$HOME/.local/share}
lib=$HOME/.local/lib/flashchess
mkdir -p "$lib" "$HOME/.local/bin" "$base/applications" "$base/icons/hicolor/512x512/apps"
cp "$here/flashchess" "$here/stockfish" "$here"/*.txt "$here/LICENSE" "$here/THIRD-PARTY.md" "$lib/"
chmod +x "$lib/flashchess" "$lib/stockfish"
ln -sf "$lib/flashchess" "$HOME/.local/bin/flashchess"
cp "$here/flashchess.png" "$base/icons/hicolor/512x512/apps/flashchess.png"
sed "s|^Exec=flashchess|Exec=$lib/flashchess|" "$here/flashchess.desktop" > "$base/applications/flashchess.desktop"
echo "flashchess ist installiert."
