{
  description = "The libraries that programs with ur-gui load at run time, for NixOS";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      forAllSystems = nixpkgs.lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
      ];
    in
    {
      # Rust itself comes from outside, for example from rustup.
      devShells = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        {
          default = pkgs.mkShell {
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [
              pkgs.fontconfig
              pkgs.libGL
              pkgs.libx11
              pkgs.libxcb
              pkgs.libxcursor
              pkgs.libxi
              pkgs.libxkbcommon
              pkgs.libxrandr
              pkgs.vulkan-loader
              pkgs.wayland
            ];
          };
        }
      );
    };
}
