use crate::config::{Disk, Sensors};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::{fs, path::Path, process::Command};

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
    // Resolve the stable parent device, skipping the dynamically assigned hwmon number.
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
            let temperature = fs::read_to_string(&input)
                .with_context(|| format!("reading {}", input.display()))?
                .trim()
                .parse::<i64>()? as f64
                / 1000.0;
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
    let device = config.disk_by_id_dir.join(&disk.id);
    let mut command = Command::new(&config.smartctl);
    command.args(["-a", "-j"]);
    if let Some(kind) = &disk.device_type {
        command.arg("-d").arg(kind);
    }
    let output = command
        .arg(&device)
        .output()
        .with_context(|| format!("executing {}", config.smartctl.display()))?;
    if !output.status.success() {
        eprintln!("WARN: smartctl {} returned {}", disk.id, output.status);
    }
    let json: Value = serde_json::from_slice(&output.stdout).context("parsing smartctl JSON")?;
    if output.status.code().is_none_or(|code| code & 0b11 != 0) {
        bail!("smartctl could not open or identify device");
    }
    let temperature = json
        .pointer("/temperature/current")
        .and_then(Value::as_f64)
        .context("SMART temperature unavailable")?;
    Ok(Reading {
        id: format!("disk:{}", disk.id),
        name: disk
            .name
            .clone()
            .unwrap_or_else(|| format!("Disk {}", disk.id)),
        temperature,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn cpu_ids_survive_hwmon_renumbering_and_missing_inputs() {
        let root = std::env::temp_dir().join(format!(
            "temperature-monitor-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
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
}
