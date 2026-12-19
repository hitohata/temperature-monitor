use crate::{config::Mqtt, sensors::Reading};
use anyhow::{Context, Result};
use rumqttc::{Client, Connection, Event, Incoming, MqttOptions, Outgoing, QoS, Transport};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    time::{Duration, Instant},
};

pub fn stable_id(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}

pub fn publish(
    config: &Mqtt,
    machine_id: &str,
    machine_name: &str,
    readings: &[Reading],
) -> Result<()> {
    let machine_id = format!("temperature-monitor-{}", stable_id(machine_id));
    let mut options = MqttOptions::new(
        &machine_id,
        &config.host,
        config.port.unwrap_or(if config.tls { 8883 } else { 1883 }),
    );
    options.set_keep_alive(Duration::from_secs(15));
    if let Some(username) = &config.username {
        let password = match &config.password_file {
            Some(path) => fs::read_to_string(path)
                .with_context(|| format!("reading password file {}", path.display()))?
                .trim_end_matches(['\r', '\n'])
                .to_owned(),
            None => config.password.clone().unwrap_or_default(),
        };
        options.set_credentials(username, password);
    }
    if config.tls {
        let transport = match &config.ca_file {
            Some(path) => Transport::tls(
                fs::read(path).with_context(|| format!("reading CA file {}", path.display()))?,
                None,
                None,
            ),
            None => {
                let loaded = rustls_native_certs::load_native_certs();
                let mut roots = rustls::RootCertStore::empty();
                roots.add_parsable_certificates(loaded.certs);
                if roots.is_empty() {
                    anyhow::bail!(
                        "no trusted system CA certificates found; configure mqtt.ca_file"
                    );
                }
                // The ring provider supports static Linux builds without a CMake dependency.
                #[allow(deprecated)]
                let tls = rustls::ClientConfig::builder_with_provider(
                    rustls::crypto::ring::default_provider().into(),
                )
                .with_safe_default_protocol_versions()?
                .with_root_certificates(roots)
                .with_no_client_auth();
                Transport::tls_with_config(rumqttc::TlsConfiguration::Rustls(std::sync::Arc::new(
                    tls,
                )))
            }
        };
        options.set_transport(transport);
    }
    let (client, mut connection) = Client::new(options, 1);
    let deadline = Instant::now() + Duration::from_secs(config.timeout_seconds);
    loop {
        if matches!(
            event(&mut connection, deadline)?,
            Event::Incoming(Incoming::ConnAck(_))
        ) {
            break;
        }
    }
    for reading in readings {
        let sensor_id = stable_id(&reading.id);
        let state_topic = format!("{}/{machine_id}/{sensor_id}/state", config.state_prefix);
        let discovery_topic = format!(
            "{}/sensor/{machine_id}/{sensor_id}/config",
            config.discovery_prefix
        );
        let payload = json!({
            "name": reading.name,
            "unique_id": format!("{machine_id}-{sensor_id}"),
            "state_topic": state_topic,
            "device_class": "temperature",
            "state_class": "measurement",
            "unit_of_measurement": "°C",
            "expire_after": config.expire_after,
            "device": { "identifiers": [machine_id], "name": machine_name },
        });
        client.publish(
            discovery_topic,
            QoS::AtLeastOnce,
            true,
            serde_json::to_vec(&payload)?,
        )?;
        wait_for_ack(&mut connection, deadline)?;
        client.publish(
            state_topic,
            QoS::AtLeastOnce,
            false,
            reading.temperature.to_string(),
        )?;
        wait_for_ack(&mut connection, deadline)?;
        eprintln!(
            "INFO: published {}: {} °C",
            reading.name, reading.temperature
        );
    }
    client.disconnect()?;
    loop {
        if matches!(
            event(&mut connection, deadline)?,
            Event::Outgoing(Outgoing::Disconnect)
        ) {
            return Ok(());
        }
    }
}

fn event(connection: &mut Connection, deadline: Instant) -> Result<Event> {
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .context("MQTT operation timed out")?;
    Ok(connection
        .recv_timeout(remaining)
        .map_err(|error| anyhow::anyhow!("waiting for MQTT event: {error:?}"))??)
}

fn wait_for_ack(connection: &mut Connection, deadline: Instant) -> Result<()> {
    loop {
        if matches!(
            event(connection, deadline)?,
            Event::Incoming(Incoming::PubAck(_))
        ) {
            return Ok(());
        }
    }
}
