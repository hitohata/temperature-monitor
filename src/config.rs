use anyhow::{Context, Result, bail};
use serde::{Deserialize, de::DeserializeOwned};
use std::{collections::HashSet, fs, path::PathBuf};

#[derive(Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "S: Deserialize<'de> + Default")
)]
pub struct Config<S> {
    pub mqtt: Mqtt,
    #[serde(default)]
    pub machine: Machine,
    #[serde(default)]
    pub sensors: S,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Machine {
    pub id: Option<String>,
    pub name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mqtt {
    pub host: String,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub password_file: Option<PathBuf>,
    #[serde(default)]
    pub tls: bool,
    pub ca_file: Option<PathBuf>,
    #[serde(default = "discovery_prefix")]
    pub discovery_prefix: String,
    #[serde(default = "state_prefix")]
    pub state_prefix: String,
    #[serde(default = "expire_after")]
    pub expire_after: u32,
    #[serde(default = "timeout")]
    pub timeout_seconds: u64,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CpuSensors {
    pub hwmon_dir: PathBuf,
}

impl Default for CpuSensors {
    fn default() -> Self {
        Self {
            hwmon_dir: "/sys/class/hwmon".into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DiskSensors {
    pub disks: Vec<Disk>,
    pub hwmon_dir: PathBuf,
    pub disk_by_id_dir: PathBuf,
    pub block_dir: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Disk {
    pub id: String,
    pub name: Option<String>,
}

impl Default for DiskSensors {
    fn default() -> Self {
        Self {
            disks: Vec::new(),
            hwmon_dir: "/sys/class/hwmon".into(),
            disk_by_id_dir: "/dev/disk/by-id".into(),
            block_dir: "/sys/class/block".into(),
        }
    }
}

fn discovery_prefix() -> String {
    "homeassistant".into()
}
fn state_prefix() -> String {
    "temperature-monitor".into()
}
fn expire_after() -> u32 {
    900
}
fn timeout() -> u64 {
    30
}

impl<S: DeserializeOwned + Default> Config<S> {
    pub fn load(path: &std::path::Path) -> Result<Self> {
        let contents =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        // Avoid logging passwords from TOML errors.
        let config: Self = toml::from_str(&contents).map_err(|error| {
            let offset = error.span().map(|span| span.start).unwrap_or(0);
            let line = contents
                .as_bytes()
                .iter()
                .take(offset)
                .filter(|&&byte| byte == b'\n')
                .count()
                + 1;
            anyhow::anyhow!("invalid TOML configuration near line {line}")
        })?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<()> {
        let mqtt = &self.mqtt;
        if mqtt.host.trim().is_empty() || mqtt.port == Some(0) || mqtt.timeout_seconds == 0 {
            bail!("MQTT host, port and timeout must be valid and nonzero");
        }
        if mqtt.password.is_some() && mqtt.password_file.is_some() {
            bail!("set only one of mqtt.password and mqtt.password_file");
        }
        if mqtt.username.is_none() && (mqtt.password.is_some() || mqtt.password_file.is_some()) {
            bail!("MQTT password requires a username");
        }
        if mqtt.ca_file.is_some() && !mqtt.tls {
            bail!("mqtt.ca_file requires TLS");
        }
        for prefix in [&mqtt.discovery_prefix, &mqtt.state_prefix] {
            if prefix.split('/').any(str::is_empty) || prefix.contains(['+', '#', '\0']) {
                bail!("invalid MQTT topic prefix");
            }
        }
        for value in [&self.machine.id, &self.machine.name].into_iter().flatten() {
            if value.trim().is_empty() {
                bail!("machine id/name must not be empty");
            }
        }
        Ok(())
    }
}

impl DiskSensors {
    pub fn validate(&self) -> Result<()> {
        let mut ids = HashSet::new();
        for disk in &self.disks {
            if disk.id.is_empty()
                || disk.id.starts_with('.')
                || disk.id.contains(['/', '\0'])
                || !ids.insert(&disk.id)
            {
                bail!("disk IDs must be unique basenames from /dev/disk/by-id");
            }
        }
        if self.disks.is_empty() {
            bail!("no disks configured");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_configuration_is_valid() {
        let cpu: Config<CpuSensors> =
            toml::from_str(include_str!("../config.cpu.example.toml")).unwrap();
        cpu.validate().unwrap();
        let hdd: Config<DiskSensors> =
            toml::from_str(include_str!("../config.hdd.example.toml")).unwrap();
        hdd.validate().unwrap();
        hdd.sensors.validate().unwrap();
        assert_eq!(cpu.mqtt.expire_after, 900);
        assert!(
            toml::from_str::<Config<CpuSensors>>(include_str!("../config.hdd.example.toml"))
                .is_err()
        );
    }

    #[test]
    fn rejects_duplicate_and_non_stable_disk_paths() {
        for id in ["ata-disk", "/dev/sda"] {
            let config: Config<DiskSensors> = toml::from_str(&format!(
                "[mqtt]\nhost='localhost'\n[[sensors.disks]]\nid='ata-disk'\n[[sensors.disks]]\nid='{id}'"
            )).unwrap();
            assert!(config.sensors.validate().is_err());
        }
    }
}
