# temperature-monitor

A Rust CLI that publishes Linux CPU and disk temperatures to Home Assistant via MQTT Discovery.

- Intel `coretemp` and AMD `k10temp` via sysfs
- SATA HDD/SSD and NVMe temperatures via sysfs
- MQTT authentication, TLS, and stable sensor IDs
- One-shot execution with a five-minute systemd timer

## Build

```sh
nix build
```

The static binary in `result/bin/temperature-monitor` needs no additional runtime packages (x86_64 or aarch64). For development, use `nix develop` and `cargo test --locked`.

## Configuration

Copy [config.example.toml](config.example.toml) to `/etc/temperature-monitor/config.toml` and edit the MQTT settings. Select whole disks from `ls /dev/disk/by-id/`.

- Machine ID and name default to `/etc/machine-id` and hostname. Override the ID if machine IDs are duplicated.
- Enable `mqtt.tls` for TLS (default port 8883). Set `mqtt.ca_file` for a private CA.
- Keep the configuration and password file readable only by root.
- Disk temperatures require kernel [drivetemp](https://docs.kernel.org/hwmon/drivetemp.html) (SATA) or NVMe hwmon support. Devices without these sensors, including some USB/RAID disks, are skipped.
- Remove obsolete `smartctl` and `device_type` configuration entries.

## Debian / OpenMediaVault

Copy the built binary and deployment files to the target machine.

```sh
sudo install -m 0755 result/bin/temperature-monitor /usr/local/bin/temperature-monitor
sudo install -d -m 0700 /etc/temperature-monitor
sudo install -m 0600 config.example.toml /etc/temperature-monitor/config.toml
sudoedit /etc/temperature-monitor/config.toml
sudo install -m 0644 deploy/debian/drivetemp.conf /etc/modules-load.d/
sudo modprobe drivetemp
sudo install -m 0644 deploy/debian/temperature-monitor.{service,timer} /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now temperature-monitor.timer
```

## NixOS

Add the flake input and include `temperature-monitor.nixosModules.default` in the system modules.

```nix
inputs.temperature-monitor.url = "github:hitohata/temperature-monitor";
```

```nix
services.temperature-monitor.enable = true;
```

Create the configuration and password file outside the Nix store, then rebuild. The module loads `drivetemp` at boot.

## Operation

```sh
sudo systemctl start temperature-monitor.service
sudo journalctl -u temperature-monitor.service -n 50
systemctl list-timers temperature-monitor.timer
```

Enable Home Assistant's MQTT integration. Allow publication to `homeassistant/sensor/+/+/config` and `temperature-monitor/+/+/state` in the broker ACL.

Discovery is retained. Temperature values expire after 15 minutes by default. Failed sensors are skipped, and a run fails if no temperatures are available or MQTT delivery fails. Removing a sensor requires clearing its retained Discovery message.

The services run as root to read the protected configuration.
