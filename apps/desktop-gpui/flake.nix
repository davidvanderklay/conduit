{
  description = "Conduit GPUI experiment";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/23bf3288d87fd6d46b0f2ef6e7050b770839f5d6";
    # GPUI needs the latest stable Rust, which nixpkgs gets weeks later.
    rust-overlay.url = "github:oxalica/rust-overlay";
    rust-overlay.inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { nixpkgs, rust-overlay, ... }:
    let
      forAll = f: nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (system:
        f (import nixpkgs { inherit system; overlays = [ rust-overlay.overlays.default ]; }));
    in {
      devShells = forAll (pkgs:
        let
          libs = with pkgs; [
            fontconfig
            freetype
            libglvnd
            libx11
            libxcb
            libxkbcommon
            mpv
            vulkan-loader
            wayland
          ];
        in {
          default = pkgs.mkShell {
            packages = [ pkgs.rust-bin.stable."1.100.0".default pkgs.pkg-config ] ++ libs;
            # GPUI and wgpu load these at run time. NixOS keeps the graphics
            # driver's own libraries, such as libcuda, in the last folder.
            LD_LIBRARY_PATH = "${pkgs.lib.makeLibraryPath libs}:/run/opengl-driver/lib";
          };
        });
    };
}
