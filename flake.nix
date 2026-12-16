{
  description = "Rust development shell and workspace package for tsunagi";

  inputs = {
    nixpkgs.url = "https://channels.nixos.org/nixos-unstable/nixexprs.tar.zst";
    crane.url = "github:ipetkov/crane";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      crane,
      rust-overlay,
    }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      };
      craneLib = (crane.mkLib pkgs).overrideToolchain (
        p: p.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml
      );
      commonArgs = {
        pname = "tsunagi";
        version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
        src = craneLib.cleanCargoSource ./.;
        cargoExtraArgs = "--locked --workspace";
        strictDeps = true;
        nativeBuildInputs = [
          pkgs.cmake
          pkgs.pkg-config
        ];
      };
      cargoArtifacts = craneLib.buildDepsOnly commonArgs;
      buildArgs = commonArgs // {
        inherit cargoArtifacts;
      };
    in
    {
      packages.${system}.default = craneLib.buildPackage buildArgs;

      checks.${system} = {
        package = self.packages.${system}.default;
        clippy = craneLib.cargoClippy (buildArgs // { cargoClippyExtraArgs = "--all-targets"; });
        fmt = craneLib.cargoFmt {
          inherit (commonArgs) pname version src;
          cargoExtraArgs = "--all";
        };
      };

      devShells.${system}.default = craneLib.devShell {
        checks = self.checks.${system};
        packages = [ pkgs.bacon ];
      };
    };
}
