{
  description = "Rust port of OpenCode";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  outputs = { self, nixpkgs }: {
    packages.x86_64-linux.default = let pkgs = nixpkgs.legacyPackages.x86_64-linux; in
      pkgs.rustPlatform.buildRustPackage {
        pname = "opencode-rust";
        version = "0.1.0";
        src = ../..;
        cargoLock.lockFile = ../../Cargo.lock;
      };
  };
}
