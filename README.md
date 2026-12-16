# tsunagi

a distributed dn42 autopeering service. work in progress. here be dragons.

The Cargo workspace contains `crates/tsunagi` (the SSH server) and `crates/menu`
(the interactive menu). Build all members with `cargo build --workspace`, then
run the server with `cargo run -p tsunagi`. The server expects the `menu` binary
beside its own executable.

`nix build` builds and installs all workspace members into one package.
`nix flake check` also runs the workspace Clippy and formatting checks.
