mod config;
mod mqtt;
mod sensors;

use anyhow::{Context, Result, bail};
use serde::de::DeserializeOwned;
use std::{env, fs, path::PathBuf, process::ExitCode};

pub fn cpu_main() -> ExitCode {
    main("cpu", sensors::collect_cpu)
}

pub fn hdd_main() -> ExitCode {
    main("hdd", sensors::collect_disks)
}

fn main<S: DeserializeOwned + Default>(
    kind: &str,
    collect: fn(&S) -> Result<Vec<sensors::Reading>>,
) -> ExitCode {
    match run(kind, collect) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ERROR: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run<S: DeserializeOwned + Default>(
    kind: &str,
    collect: fn(&S) -> Result<Vec<sensors::Reading>>,
) -> Result<()> {
    let mut args = env::args_os().skip(1);
    let config_path = match args.next() {
        None => PathBuf::from(format!("/etc/temperature-monitor/{kind}.toml")),
        Some(arg) if arg == "--help" || arg == "-h" => {
            println!(
                "Usage: temperature-monitor-{kind} [--config PATH]\nCollect {kind} temperatures and publish them using MQTT Discovery."
            );
            return Ok(());
        }
        Some(arg) if arg == "--version" => {
            println!("temperature-monitor-{kind} {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some(arg) if arg == "--config" => {
            PathBuf::from(args.next().context("--config requires a path")?)
        }
        Some(_) => bail!("unknown argument; see --help"),
    };
    if args.next().is_some() {
        bail!("unexpected argument; see --help");
    }
    let config = config::Config::<S>::load(&config_path)?;
    let machine_id = match config.machine.id {
        Some(id) => id,
        None => fs::read_to_string("/etc/machine-id")
            .context("reading machine ID; configure machine.id to override")?
            .trim()
            .to_owned(),
    };
    if machine_id.is_empty() || machine_id == "uninitialized" {
        bail!("machine ID is invalid; configure machine.id");
    }
    let machine_name = config.machine.name.unwrap_or_else(|| {
        fs::read_to_string("/proc/sys/kernel/hostname")
            .ok()
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| machine_id.clone())
    });
    let readings = collect(&config.sensors)?;
    if readings.is_empty() {
        bail!("no temperature readings available");
    }
    mqtt::publish(&config.mqtt, &machine_id, &machine_name, kind, &readings)
}
