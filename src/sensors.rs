use crate::config::{Disk, Sensors};
use anyhow::{bail, Context, Result};
use std::{fs, path::Path};

pub struct Reading {
    pub id: String,
    pub name: String,
    pub temperature: f64,
}

pub fn collect(config: &Sensors) -> Vec<Reading> {
    let mut readings = Vec::new();
    if config.cpu {
        match cpu(&config.hwmon_dir) {
            Ok(sensors) if sensors.is_empty() => {
                eprintln!("WARN: no readable CPU temperature sensors")
            }
            Ok(sensors) => readings.extend(sensors),
            Err(error) => eprintln!("WARN: CPU: {error:#}"),
        }
    }
    for disk in &config.disks {
        match disk_temperature(config, disk) {
            Ok(reading) => readings.push(reading),
            Err(error) => eprintln!("WARN: disk {}: {error:#}", disk.id),
        }
    }
    readings
}

fn cpu(root: &Path) -> Result<Vec<Reading>> {
    let mut readings = Vec::new();
    for entry in fs::read_dir(root).with_context(|| format!("reading {}", root.display()))? {
        let result = entry
            .context("reading hwmon entry")
            .and_then(|entry| cpu_chip(&entry.path()));
        match result {
            Ok(sensors) => readings.extend(sensors),
            Err(error) => eprintln!("WARN: CPU hwmon: {error:#}"),
        }
    }
    readings.sort_by(|first, second| first.id.cmp(&second.id));
    Ok(readings)
}

fn cpu_chip(path: &Path) -> Result<Vec<Reading>> {
    let name = fs::read_to_string(path.join("name"))
        .with_context(|| format!("reading {} name", path.display()))?;
    let driver = name.trim();
    if !matches!(driver, "coretemp" | "k10temp") {
        return Ok(Vec::new());
    }
    // Skip the dynamic hwmon number.
    let canonical = path.canonicalize()?;
    let parent = canonical.parent().context("missing hwmon parent")?;
    let device = if parent.file_name().is_some_and(|name| name == "hwmon") {
        parent.parent().context("missing physical hwmon device")?
    } else {
        parent
    };
    let mut readings = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                eprintln!("WARN: hwmon entry: {error}");
                continue;
            }
        };
        let filename = entry.file_name();
        let Some(filename) = filename.to_str() else {
            continue;
        };
        let Some(index) = filename
            .strip_prefix("temp")
            .and_then(|name| name.strip_suffix("_label"))
        else {
            continue;
        };
        if index.is_empty() || !index.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        let result = (|| -> Result<Option<Reading>> {
            let label = fs::read_to_string(entry.path())?;
            let label = label.trim();
            if !(driver == "coretemp" && label.starts_with("Package id ")
                || driver == "k10temp" && matches!(label, "Tctl" | "Tdie"))
            {
                return Ok(None);
            }
            let input = path.join(format!("temp{index}_input"));
            let temperature = read_temperature(&input)?;
            let id = format!("cpu:{driver}:{}:{label}", device.display());
            let chip = device.file_name().unwrap_or_default().to_string_lossy();
            Ok(Some(Reading {
                id,
                name: format!("CPU {label} ({chip})"),
                temperature,
            }))
        })();
        match result {
            Ok(Some(reading)) => readings.push(reading),
            Ok(None) => (),
            Err(error) => eprintln!("WARN: {}: {error:#}", entry.path().display()),
        }
    }
    Ok(readings)
}

fn disk_temperature(config: &Sensors, disk: &Disk) -> Result<Reading> {
    let path = config.disk_by_id_dir.join(&disk.id);
    let device = path
        .canonicalize()
        .with_context(|| format!("resolving {}", path.display()))?;
    let block = config
        .block_dir
        .join(device.file_name().context("missing block device name")?);
    if block.join("partition").exists() {
        bail!("select a whole disk instead of a partition");
    }
    let parent = block
        .join("device")
        .canonicalize()
        .context("resolving physical disk")?;
    let mut read_error = None;
    let mut temperature = None;
    for entry in fs::read_dir(&config.hwmon_dir)? {
        let Ok(entry) = entry else { continue };
        let chip = entry.path();
        let Ok(name) = fs::read_to_string(chip.join("name")) else {
            continue;
        };
        if !matches!(name.trim(), "drivetemp" | "nvme") {
            continue;
        }
        if chip.join("device").canonicalize().ok().as_ref() != Some(&parent) {
            continue;
        }
        match read_temperature(&chip.join("temp1_input")) {
            Ok(value) => {
                temperature = Some(value);
                break;
            }
            Err(error) => read_error = Some(error),
        }
    }
    let temperature = match (temperature, read_error) {
        (Some(value), _) => value,
        (None, Some(error)) => return Err(error),
        (None, None) => {
            bail!("disk temperature unavailable (check drivetemp or NVMe hwmon support)")
        }
    };
    Ok(Reading {
        id: format!("disk:{}", disk.id),
        name: disk
            .name
            .clone()
            .unwrap_or_else(|| format!("Disk {}", disk.id)),
        temperature,
    })
}

fn read_temperature(path: &Path) -> Result<f64> {
    let value = fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?
        .trim()
        .parse::<i64>()
        .with_context(|| format!("parsing {}", path.display()))?;
    Ok(value as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_root() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "temperature-monitor-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn cpu_ids_survive_hwmon_renumbering_and_missing_inputs() {
        let root = test_root();
        let device = root.join("coretemp.0/hwmon");
        let chip = device.join("hwmon0");
        fs::create_dir_all(&chip).unwrap();
        fs::write(chip.join("name"), "coretemp\n").unwrap();
        fs::write(chip.join("temp1_label"), "Package id 0\n").unwrap();
        fs::write(chip.join("temp1_input"), "47500\n").unwrap();
        fs::write(chip.join("temp2_label"), "Package id 1\n").unwrap();
        fs::write(chip.join("temp3_label"), "Core 0\n").unwrap();
        fs::write(chip.join("temp3_input"), "41000\n").unwrap();
        let original = cpu(&device).unwrap();
        fs::rename(chip, device.join("hwmon7")).unwrap();
        let renumbered = cpu(&device).unwrap();
        fs::remove_dir_all(root).unwrap();
        assert_eq!(original.len(), 1);
        assert_eq!(renumbered.len(), 1);
        assert_eq!(original[0].id, renumbered[0].id);
        assert_eq!(renumbered[0].temperature, 47.5);
    }

    #[test]
    fn disk_temperatures_match_physical_devices() {
        let root = test_root();
        let mut config = Sensors {
            cpu: false,
            hwmon_dir: root.join("hwmon"),
            disk_by_id_dir: root.join("by-id"),
            block_dir: root.join("block"),
            ..Sensors::default()
        };
        fs::create_dir_all(&config.hwmon_dir).unwrap();
        fs::create_dir_all(&config.disk_by_id_dir).unwrap();
        fs::create_dir_all(root.join("dev")).unwrap();
        for (id, node, driver, hwmon, temp) in [
            ("ata-disk", "sda", "drivetemp", "hwmon7", Some("35400")),
            ("nvme-disk", "nvme0n1", "nvme", "hwmon2", Some("41200")),
            ("ata-bad", "sdb", "drivetemp", "hwmon1", None),
        ] {
            let device = root.join("devices").join(node);
            let block = config.block_dir.join(node);
            let chip = config.hwmon_dir.join(hwmon);
            let dev = root.join("dev").join(node);
            fs::create_dir_all(&device).unwrap();
            fs::create_dir_all(&block).unwrap();
            fs::create_dir_all(&chip).unwrap();
            fs::write(&dev, "").unwrap();
            symlink(dev, config.disk_by_id_dir.join(id)).unwrap();
            symlink(&device, block.join("device")).unwrap();
            symlink(&device, chip.join("device")).unwrap();
            fs::write(chip.join("name"), driver).unwrap();
            if let Some(temp) = temp {
                fs::write(chip.join("temp1_input"), temp).unwrap();
            }
            config.disks.push(Disk {
                id: id.into(),
                name: None,
            });
        }
        let original = collect(&config);
        fs::rename(
            config.hwmon_dir.join("hwmon7"),
            config.hwmon_dir.join("hwmon9"),
        )
        .unwrap();
        let renumbered = collect(&config);
        fs::write(config.block_dir.join("sda/partition"), "1").unwrap();
        assert!(disk_temperature(&config, &config.disks[0]).is_err());
        fs::remove_dir_all(root).unwrap();
        assert_eq!(original.len(), 2);
        assert_eq!(original[0].temperature, 35.4);
        assert_eq!(original[1].temperature, 41.2);
        assert_eq!(original[0].id, renumbered[0].id);
        assert_eq!(original[1].id, renumbered[1].id);
    }
}
