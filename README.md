# temperature-monitor

Independent one-shot Rust CLIs publish Linux temperatures to Home Assistant via MQTT Discovery.

- `temperature-monitor-hdd`: SATA HDD/SSD and NVMe via sysfs
- `temperature-monitor-cpu`: Intel `coretemp` and AMD `k10temp` via sysfs

Each monitor has its own TOML configuration and systemd timer (five minutes by default).

## Build and distribute (RPi)

On a 64-bit Raspberry Pi with Nix, build the HDD archive and copy it over the LAN:

```sh
nix build .#hdd-dist
scp result/*.tar.gz user@omv-host:/tmp/
```

Use `.#cpu-dist` for CPU monitoring. Builds target the local architecture by default. Explicit targets include `.#hdd-aarch64-linux-dist` and `.#hdd-x86_64-linux-dist` (cross-buildable).

Archives contain static binaries, example configuration, and systemd units. No runtime packages or public hosting are required. Keep actual MQTT settings on the monitored machine.

## OpenMediaVault / Debian

On the target machine, extract the archive and install the HDD monitor:

```sh
mkdir -p /tmp/temperature-monitor-hdd
tar -xzf /tmp/temperature-monitor-hdd-aarch64-linux.tar.gz -C /tmp/temperature-monitor-hdd
cd /tmp/temperature-monitor-hdd
sudo install -m 0755 temperature-monitor-hdd /usr/local/bin/
sudo install -d -m 0700 /etc/temperature-monitor
sudo install -m 0600 config.hdd.example.toml /etc/temperature-monitor/hdd.toml
sudoedit /etc/temperature-monitor/hdd.toml
sudo install -m 0644 drivetemp.conf /etc/modules-load.d/
sudo modprobe drivetemp
sudo install -m 0644 temperature-monitor-hdd.{service,timer} /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now temperature-monitor-hdd.timer
```

For CPU monitoring, use the CPU archive and `cpu.toml` without the drivetemp steps. For other architectures, use the matching archive.

## Configuration

- Set MQTT host, credentials and TLS in the respective example TOML file.
- Select whole disks from `ls /dev/disk/by-id/` in `hdd.toml`.
- Machine ID and name default to `/etc/machine-id` and hostname. Use the same machine ID for both monitors.
- SATA needs kernel [drivetemp](https://docs.kernel.org/hwmon/drivetemp.html). NVMe needs hwmon support. Devices without these sensors are skipped.

## NixOS

Include this flake's `nixosModules.default` in the system modules. Create the runtime TOML files outside the Nix store.

```nix
services.temperature-monitor = {
  hdd.enable = true;
  # cpu.enable = true;
  # hdd.interval = "5min";
};
```

## Operation

```sh
sudo systemctl start temperature-monitor-hdd.service
sudo journalctl -u temperature-monitor-hdd.service -n 50
systemctl list-timers 'temperature-monitor-*'
```

Enable the MQTT integration in Home Assistant. Discovery and state topics default to `homeassistant/sensor/+/+/config` and `temperature-monitor/+/+/state`. Temperature values expire after 15 minutes by default.

For development, use `nix develop` and `cargo test --locked`. Dependencies and build inputs are pinned in `Cargo.toml`, `Cargo.lock`, and `flake.lock`.
