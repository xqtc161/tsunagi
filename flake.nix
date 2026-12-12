{
  description = "A very basic flake";

  inputs.nixpkgs.url = "https://channels.nixos.org/nixos-unstable/nixexprs.tar.zst";

  outputs =
    inputs:

    let
      pkgs = import inputs.nixpkgs { system = "x86_64-linux"; };
    in

    {
      devShells.x86_64-linux.default = pkgs.mkShell {
        packages = with pkgs; [
          rustc
          cargo
          clippy
          bacon
          rust-analyzer
          rustfmt
        ];
      };
    };

}
