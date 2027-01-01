{
  description = "flashchess – understand your chess games, locally";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      eachSystem = nixpkgs.lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
      ];
      package = system: nixpkgs.legacyPackages.${system}.callPackage ./nix/package.nix { };
    in
    {
      packages = eachSystem (system: {
        default = package system;
      });

      overlays.default = final: _: {
        flashchess = final.callPackage ./nix/package.nix { };
      };

      # `nix develop`: everything `cargo run` needs.
      devShells = eachSystem (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        {
          default = pkgs.mkShell {
            inputsFrom = [ (package system) ];
            packages = [
              pkgs.clippy
              pkgs.rustfmt
              pkgs.stockfish
            ];
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [
              pkgs.libGL
              pkgs.libxkbcommon
              pkgs.vulkan-loader
              pkgs.wayland
            ];
          };
        }
      );

      formatter = eachSystem (system: nixpkgs.legacyPackages.${system}.nixfmt);
    };
}
