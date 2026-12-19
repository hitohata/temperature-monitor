flake: { config, lib, pkgs, ... }:
let
  cfg = config.services.temperature-monitor;
  kinds = [ "cpu" "hdd" ];
  packages = flake.packages.${pkgs.stdenv.hostPlatform.system};
  monitorOptions = kind: {
    enable = lib.mkEnableOption "${kind} temperature monitor";
    package = lib.mkPackageOption packages kind { };
    configFile = lib.mkOption {
      type = lib.types.str;
      default = "/etc/temperature-monitor/${kind}.toml";
      description = "Path to the runtime TOML file.";
    };
    interval = lib.mkOption {
      type = lib.types.str;
      default = "5min";
      description = "Systemd timer interval.";
    };
  };
  monitorConfig = kind: let
    monitor = cfg.${kind};
    name = "temperature-monitor-${kind}";
  in lib.mkIf monitor.enable {
    systemd.services.${name} = {
      description = "Publish ${kind} temperatures via MQTT";
      wants = [ "network-online.target" ];
      after = [ "network-online.target" ] ++ lib.optional (kind == "hdd") "systemd-modules-load.service";
      serviceConfig = {
        Type = "oneshot";
        ExecStart = "${lib.getExe' monitor.package name} --config ${lib.escapeShellArg monitor.configFile}";
        TimeoutStartSec = "4min";
        User = "root";
        NoNewPrivileges = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
      };
    };
    systemd.timers.${name} = {
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnBootSec = "1min";
        OnUnitActiveSec = monitor.interval;
        AccuracySec = "1s";
      };
    };
  };
in {
  options.services.temperature-monitor = lib.genAttrs kinds monitorOptions;
  config = lib.mkMerge ([ (lib.mkIf cfg.hdd.enable {
    boot.kernelModules = [ "drivetemp" ];
  }) ] ++ map monitorConfig kinds);
}
