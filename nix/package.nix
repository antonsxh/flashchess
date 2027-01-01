{
  lib,
  rustPlatform,
  pkg-config,
  makeWrapper,
  alsa-lib,
  aws-lc,
  fontconfig,
  freetype,
  libGL,
  libxcb,
  libxkbcommon,
  vulkan-loader,
  wayland,
  stockfish,
}:

rustPlatform.buildRustPackage {
  pname = "flashchess";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../.cargo
      ../Cargo.lock
      ../Cargo.toml
      ../assets
      ../crates
      ../packaging
      ../xtask
    ];
  };
  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = [
    "--package"
    "flashchess"
  ];
  # Die Tests laufen in der CI mit einem schnelleren Profil.
  doCheck = false;

  nativeBuildInputs = [
    pkg-config
    makeWrapper
  ];
  buildInputs = [
    alsa-lib
    # nixpkgs bindet aws-lc-sys an diese Bibliothek, statt sie mitzubauen.
    aws-lc
    fontconfig
    freetype
    libxcb
    libxkbcommon
    wayland
  ];

  postInstall = ''
    install -Dm644 packaging/flashchess.desktop -t $out/share/applications
    for size in 32 48 64 128 256 512; do
      install -Dm644 assets/icons/$size.png $out/share/icons/hicolor/''${size}x$size/apps/flashchess.png
    done
    install -Dm644 assets/icon.svg $out/share/icons/hicolor/scalable/apps/flashchess.svg
  '';

  # Grafik- und Fensterbibliotheken lädt das Programm erst beim Start.
  postFixup = ''
    wrapProgram $out/bin/flashchess \
      --set-default FLASHCHESS_STOCKFISH ${lib.getExe stockfish} \
      --prefix LD_LIBRARY_PATH : ${
        lib.makeLibraryPath [
          libGL
          libxkbcommon
          vulkan-loader
          wayland
        ]
      }
  '';

  meta = {
    description = "Analyse chess games locally with Stockfish";
    homepage = "https://github.com/antonsxh/flashchess";
    license = lib.licenses.gpl3Plus;
    mainProgram = "flashchess";
    platforms = lib.platforms.linux;
  };
}
