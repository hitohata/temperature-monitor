{
  description = "Linux temperature monitors with Home Assistant MQTT Discovery";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs = { self, nixpkgs }:
    let
      lib = nixpkgs.lib;
      systems = [ "x86_64-linux" "aarch64-linux" ];
      kinds = [ "cpu" "hdd" ];
      forSystems = lib.genAttrs systems;
      build = pkgs: kind: pkgs.rustPlatform.buildRustPackage {
        pname = "temperature-monitor-${kind}";
        version = "0.1.0";
        src = lib.cleanSource self;
        cargoLock.lockFile = ./Cargo.lock;
        cargoBuildFlags = [ "--locked" "--bin" "temperature-monitor-${kind}" ];
        cargoCheckFlags = [ "--locked" ];
        doCheck = pkgs.stdenv.buildPlatform.canExecute pkgs.stdenv.hostPlatform;
      };
      distribution = pkgs: target: kind: package:
        let name = "temperature-monitor-${kind}";
        in pkgs.runCommand "${name}-${target}-dist" { } ''
          mkdir -p "$out" bundle
          cp ${package}/bin/${name} bundle/
          cp ${./.}/config.${kind}.example.toml bundle/
          cp ${./deploy/debian}/${name}.{service,timer} bundle/
          ${lib.optionalString (kind == "hdd") "cp ${./deploy/debian/drivetemp.conf} bundle/drivetemp.conf"}
          tar --sort=name --mtime=@1 --owner=0 --group=0 --numeric-owner \
            -czf "$out/${name}-${target}.tar.gz" -C bundle .
        '';
    in {
      packages = forSystems (system:
        let
          pkgs = import nixpkgs { inherit system; };
          targetPkgs = target:
            if target == system then pkgs.pkgsStatic
            else if target == "x86_64-linux" then pkgs.pkgsCross.musl64.pkgsStatic
            else pkgs.pkgsCross.aarch64-multiplatform-musl.pkgsStatic;
          targets = lib.genAttrs systems (target: lib.genAttrs kinds (kind: build (targetPkgs target) kind));
          namedTargets = lib.mergeAttrsList (map (target:
            lib.mergeAttrsList (map (kind: {
              "${kind}-${target}" = targets.${target}.${kind};
              "${kind}-${target}-dist" = distribution pkgs target kind targets.${target}.${kind};
            }) kinds)
          ) systems);
          local = targets.${system};
        in namedTargets // local // {
          default = local.hdd;
          cpu-dist = distribution pkgs system "cpu" local.cpu;
          hdd-dist = distribution pkgs system "hdd" local.hdd;
        });
      devShells = forSystems (system:
        let pkgs = import nixpkgs { inherit system; };
        in {
          default = pkgs.mkShell {
            packages = with pkgs; [ cargo rustc rustfmt clippy mosquitto ];
          };
        });
      nixosModules.default = import ./deploy/nixos/module.nix self;
    };
}
