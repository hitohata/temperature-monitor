{
  description = "Linux temperature monitor with Home Assistant MQTT Discovery";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forSystems = nixpkgs.lib.genAttrs systems;
      build = pkgs: pkgs.rustPlatform.buildRustPackage {
        pname = "temperature-monitor";
        version = "0.1.0";
        src = nixpkgs.lib.cleanSource self;
        cargoLock.lockFile = ./Cargo.lock;
      };
    in {
      packages = forSystems (system:
        let pkgs = import nixpkgs { inherit system; };
        in {
          default = build pkgs.pkgsStatic;
          native = build pkgs;
        });
      devShells = forSystems (system:
        let pkgs = import nixpkgs { inherit system; };
        in {
          default = pkgs.mkShell {
            packages = with pkgs; [ cargo rustc rustfmt clippy smartmontools mosquitto ];
          };
        });
      nixosModules.default = import ./deploy/nixos/module.nix self;
    };
}
