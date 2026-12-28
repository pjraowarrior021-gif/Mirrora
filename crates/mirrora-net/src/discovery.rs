//! Unauthenticated LAN discovery beacon for MIRRORA Link.
//!
//! Discovery deliberately reveals only public identity data (name, device id, port, certificate
//! fingerprint). It never grants trust: discovered peers must still be paired with a code/QR.

use crate::NetError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::net::UdpSocket;

pub const DISCOVERY_MAGIC: &str = "MIRRORA_DISCOVER_V1";
pub const DISCOVERY_PORT: u16 = mirrora_core::DISCOVERY_PORT;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryBeacon {
    pub v: u32,
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub kind: String,
    pub port: u16,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredPeer {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub kind: String,
    pub port: u16,
    pub fingerprint: String,
    /// Source IP of the UDP reply. Not authenticated until pairing.
    pub address: String,
}

impl DiscoveredPeer {
    pub fn host_port(&self) -> String {
        if self.address.contains(':') && !self.address.starts_with('[') {
            format!("[{}]:{}", self.address, self.port)
        } else {
            format!("{}:{}", self.address, self.port)
        }
    }
}

pub struct DiscoveryResponder {
    task: tokio::task::JoinHandle<()>,
    port: u16,
}

impl DiscoveryResponder {
    pub fn port(&self) -> u16 {
        self.port
    }
    pub fn stop(self) {
        self.task.abort();
    }
}

impl Drop for DiscoveryResponder {
    fn drop(&mut self) {
        // Abort only if the handle was not consumed by `stop` (aborting a finished task is a no-op).
        self.task.abort();
    }
}

/// Bind the discovery responder on all IPv4 interfaces on the standard port.
pub fn spawn_responder(beacon: DiscoveryBeacon) -> Result<DiscoveryResponder, NetError> {
    spawn_responder_on(beacon, DISCOVERY_PORT)
}

/// Bind the discovery responder on a specific UDP port (used by tests).
pub fn spawn_responder_on(
    beacon: DiscoveryBeacon,
    port: u16,
) -> Result<DiscoveryResponder, NetError> {
    let std_sock = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
    std_sock.set_nonblocking(true)?;
    let socket = UdpSocket::from_std(std_sock)?;
    let task = tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        loop {
            match socket.recv_from(&mut buf).await {
                Ok((len, src)) => {
                    if len > 256 || &buf[..len] != DISCOVERY_MAGIC.as_bytes() {
                        continue;
                    }
                    if let Ok(json) = serde_json::to_vec(&beacon) {
                        let _ = socket.send_to(&json, src).await;
                    }
                }
                Err(_) => {
                    // Transient ICMP/port errors on Windows must not kill the responder.
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
        }
    });
    Ok(DiscoveryResponder { task, port })
}

/// Broadcast a discovery probe on the given port and collect replies until `timeout` elapses.
pub async fn discover_on(
    port: u16,
    timeout: Duration,
    exclude_device_id: Option<&str>,
) -> Result<Vec<DiscoveredPeer>, NetError> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    socket.set_broadcast(true)?;
    let _ = socket
        .send_to(
            DISCOVERY_MAGIC.as_bytes(),
            SocketAddr::from((Ipv4Addr::BROADCAST, port)),
        )
        .await;
    let _ = socket
        .send_to(
            DISCOVERY_MAGIC.as_bytes(),
            SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        )
        .await;

    let deadline = tokio::time::Instant::now() + timeout;
    let mut peers: Vec<DiscoveredPeer> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut buf = [0u8; 2048];
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline - now;
        match tokio::time::timeout(remaining, socket.recv_from(&mut buf)).await {
            Ok(Ok((len, src))) => {
                let Ok(beacon) = serde_json::from_slice::<DiscoveryBeacon>(&buf[..len]) else {
                    continue;
                };
                if beacon.v != 1
                    || beacon.port == 0
                    || beacon.fingerprint.len() != 64
                    || beacon.device_id.is_empty()
                {
                    continue;
                }
                if exclude_device_id
                    .map(|ex| ex == beacon.device_id)
                    .unwrap_or(false)
                {
                    continue;
                }
                // Prefer a real LAN address over loopback when the same peer answers both probes.
                let addr_ip: IpAddr = src.ip();
                if let Some(existing) = peers.iter_mut().find(|p| p.device_id == beacon.device_id) {
                    if existing.address == "127.0.0.1" && !addr_ip.is_loopback() {
                        existing.address = addr_ip.to_string();
                    }
                    continue;
                }
                if !seen.insert(beacon.device_id.clone()) {
                    continue;
                }
                peers.push(DiscoveredPeer {
                    device_id: beacon.device_id,
                    name: beacon.name,
                    platform: beacon.platform,
                    kind: beacon.kind,
                    port: beacon.port,
                    fingerprint: beacon.fingerprint,
                    address: addr_ip.to_string(),
                });
            }
            Ok(Err(_)) => {
                // Ignore Windows UDP connection-reset notifications and keep listening.
                continue;
            }
            Err(_) => break,
        }
    }
    peers.sort_by_key(|a| a.name.to_lowercase());
    Ok(peers)
}

pub async fn discover(
    timeout: Duration,
    exclude_device_id: Option<&str>,
) -> Result<Vec<DiscoveredPeer>, NetError> {
    discover_on(DISCOVERY_PORT, timeout, exclude_device_id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free_udp_port() -> u16 {
        let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        s.local_addr().unwrap().port()
    }

    #[tokio::test]
    async fn responder_answers_discovery_and_is_excludable() {
        let port = free_udp_port();
        let beacon = DiscoveryBeacon {
            v: 1,
            device_id: "peer-1".into(),
            name: "Studio PC".into(),
            platform: "windows".into(),
            kind: "windows_pc".into(),
            port: 45823,
            fingerprint: "ab".repeat(32),
        };
        let responder = spawn_responder_on(beacon, port).unwrap();
        let peers = discover_on(port, Duration::from_millis(350), Some("someone-else"))
            .await
            .unwrap();
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].name, "Studio PC");
        assert!(!peers[0].address.is_empty());
        assert_eq!(peers[0].host_port(), format!("{}:45823", peers[0].address));
        assert_eq!(peers[0].fingerprint, "ab".repeat(32));

        let excluded = discover_on(port, Duration::from_millis(250), Some("peer-1"))
            .await
            .unwrap();
        assert!(excluded.is_empty());
        responder.stop();
    }
}
