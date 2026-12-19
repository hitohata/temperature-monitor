flake: { config, lib, pkgs, ... }:
let
  cfg = config.services.temperature-monitor;
in {
  options.services.temperature-monitor = {
    enable = lib.mkEnableOption "Linux temperature monitor";
    package = lib.mkPackageOption flake.packages.${pkgs.stdenv.hostPlatform.system} "default" { };
    configFile = lib.mkOption {
      type = lib.types.str;
      default = "/etc/temperature-monitor/config.toml";
      description = "Absolute path to the runtime TOML configuration file.";
    };
    interval = lib.mkOption {
      type = lib.types.str;
      default = "5min";
      description = "Systemd timer interval between runs.";
    };
  };
  config = lib.mkIf cfg.enable {
    boot.kernelModules = [ "drivetemp" ];
    systemd.services.temperature-monitor = {
      description = "Publish Linux temperatures via MQTT";
      wants = [ "network-online.target" ];
      after = [ "network-online.target" ];
      serviceConfig = {
        Type = "oneshot";
        ExecStart = "${lib.getExe' cfg.package "temperature-monitor"} --config ${lib.escapeShellArg cfg.configFile}";
        TimeoutStartSec = "4min";
        User = "root";
        NoNewPrivileges = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
      };
    };
    systemd.timers.temperature-monitor = {
      description = "Run temperature monitor periodically";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnBootSec = "1min";
        OnUnitActiveSec = cfg.interval;
        AccuracySec = "1s";
      };
    };
  };
}
