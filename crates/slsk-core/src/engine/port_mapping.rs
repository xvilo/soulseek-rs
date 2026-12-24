//! Asking the router to forward our listen port, through `UPnP`. It runs in
//! its own task and only reports a status, so a slow or missing router
//! never holds up the engine.

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::Duration;

use igd_next::aio::Gateway;
use igd_next::aio::tokio::{Tokio, search_gateway};
use igd_next::{PortMappingProtocol, SearchOptions};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use super::{Background, Engine, PortMappingMode};
use crate::api::PortStatus;

const DESCRIPTION: &str = "Seek";

pub(super) struct PortMapping {
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct MappingTimes {
    /// How long each request to the router may take.
    pub timeout: Duration,
    pub lease: Duration,
}

impl PortMapping {
    pub fn start(
        port: u16,
        times: MappingTimes,
        events: mpsc::UnboundedSender<Background>,
    ) -> Self {
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(keep_mapped(port, times, stopped, events));
        Self { stop, task }
    }

    /// Removes the mapping in the background. The returned task finishes
    /// once the router has answered or the timeout has passed.
    pub fn stop(self) -> JoinHandle<()> {
        let _ = self.stop.send(());
        self.task
    }
}

impl Engine {
    pub(super) fn start_port_mapping(&mut self) {
        self.stop_port_mapping();
        self.forget_port_check();
        let Some(port) = self.listener.as_ref().map(|listener| listener.port) else {
            return;
        };
        if self.config.port_mapping == PortMappingMode::Disabled
            || !self.settings.network.port_mapping
        {
            self.set_port_status(PortStatus::Unmapped);
            self.port_settled();
            return;
        }
        self.set_port_status(PortStatus::Unknown);
        let times = MappingTimes {
            timeout: self.config.port_mapping_timeout,
            lease: self.config.port_mapping_lease,
        };
        self.port_mapping = Some(PortMapping::start(port, times, self.inbox.clone()));
    }

    /// The old mapping is removed in the background.
    pub(super) fn stop_port_mapping(&mut self) {
        if let Some(mapping) = self.port_mapping.take() {
            self.port_release = Some(mapping.stop());
        }
    }
}

/// Maps the port, then renews the lease halfway through until stopped. Once
/// stopped it reports nothing more, since a newer status may be out already.
async fn keep_mapped(
    port: u16,
    times: MappingTimes,
    mut stopped: oneshot::Receiver<()>,
    events: mpsc::UnboundedSender<Background>,
) {
    let search = tokio::time::timeout(times.timeout, find_gateway(times.timeout));
    let found = tokio::select! {
        found = search => found,
        _ = &mut stopped => return,
    };
    let gateway = match found {
        Ok(Ok(gateway)) => gateway,
        Ok(Err(reason)) => return report(&events, PortStatus::Failed { reason }),
        Err(_) => return report(&events, no_answer()),
    };
    loop {
        let mapping = tokio::time::timeout(times.timeout, map_port(&gateway, port, times.lease));
        let status = match mapping.await {
            Ok(Ok(())) => PortStatus::Mapped {
                external_port: port,
            },
            Ok(Err(reason)) => PortStatus::Failed { reason },
            Err(_) => no_answer(),
        };
        let mapped = matches!(status, PortStatus::Mapped { .. });
        if !matches!(stopped.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
            if mapped {
                break;
            }
            return;
        }
        report(&events, status);
        if !mapped {
            return;
        }
        tokio::select! {
            () = tokio::time::sleep(times.lease / 2) => {}
            _ = &mut stopped => break,
        }
    }
    let removal = gateway.remove_port(PortMappingProtocol::TCP, port);
    match tokio::time::timeout(times.timeout, removal).await {
        Ok(Ok(())) => {}
        Ok(Err(err)) => tracing::debug!(%err, "could not remove the port mapping"),
        Err(_) => tracing::debug!("the router did not answer the port removal"),
    }
}

fn report(events: &mpsc::UnboundedSender<Background>, status: PortStatus) {
    let _ = events.send(Background::Port(status));
}

fn no_answer() -> PortStatus {
    PortStatus::Failed {
        reason: "The router did not answer".into(),
    }
}

async fn find_gateway(timeout: Duration) -> Result<Gateway<Tokio>, String> {
    let mut options = SearchOptions::default();
    options.timeout = Some(timeout);
    search_gateway(options)
        .await
        .map_err(|err| format!("No UPnP router found: {err}"))
}

async fn map_port(gateway: &Gateway<Tokio>, port: u16, lease: Duration) -> Result<(), String> {
    let local_ip = local_ip_towards(gateway.addr)
        .ok_or_else(|| "Could not tell which address the router reaches us on".to_owned())?;
    let lease = u32::try_from(lease.as_secs()).unwrap_or(u32::MAX);
    gateway
        .add_port(
            PortMappingProtocol::TCP,
            port,
            SocketAddr::new(local_ip, port),
            lease,
            DESCRIPTION,
        )
        .await
        .map_err(|err| format!("The router refused the port mapping: {err}"))
}

/// Connecting a UDP socket sends nothing, but makes the OS pick the local
/// address it would use to reach the router.
fn local_ip_towards(gateway: SocketAddr) -> Option<IpAddr> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(gateway).ok()?;
    Some(socket.local_addr().ok()?.ip())
}
