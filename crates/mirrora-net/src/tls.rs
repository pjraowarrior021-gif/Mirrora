//! TLS 1.3 configuration for MIRRORA Link using rustls + ring.
//!
//! Certificate validation is replaced by explicit SHA-256 certificate pinning (or pairing-mode
//! acceptance, gated at the application layer). Signature verification always uses rustls'
//! audited implementations with the ring provider's algorithm set.

use crate::{fingerprint_hex, DeviceIdentity, NetError};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{
    verify_tls12_signature, verify_tls13_signature, CryptoProvider, WebPkiSupportedAlgorithms,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, Error as TlsError, SignatureScheme};
use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, TlsConnector};

pub type ClientStream = tokio_rustls::client::TlsStream<TcpStream>;
pub type ServerStream = tokio_rustls::server::TlsStream<TcpStream>;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(12);
const SERVER_NAME: &str = "mirrora-link";

#[derive(Debug, Clone)]
pub enum VerifyMode {
    /// Accept any peer certificate at the TLS layer. ONLY valid while a pairing window is open;
    /// the application layer must authenticate with the short-lived pairing code/token.
    Pairing,
    /// Require one exact pinned certificate fingerprint.
    Pinned([u8; 32]),
    /// Require any fingerprint from this set (server: trusted devices; client: trusted hosts).
    PinnedAny(HashSet<[u8; 32]>),
}

pub fn fp_bytes(hex_fp: &str) -> Result<[u8; 32], NetError> {
    let bytes = hex::decode(hex_fp.trim())
        .map_err(|_| NetError::InvalidEndpoint("Fingerprint is not valid hex.".into()))?;
    if bytes.len() != 32 {
        return Err(NetError::InvalidEndpoint(
            "Fingerprint must be 32 bytes (SHA-256).".into(),
        ));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

#[allow(deprecated)] // ring is pinned to avoid C/NASM build requirements on Windows GNU.
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn cert_key(identity: &DeviceIdentity) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
    let cert = CertificateDer::from(identity.cert_der.clone());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key_der.clone()));
    (vec![cert], key)
}

fn matches_fp(cert: &CertificateDer<'_>, allowed: &HashSet<[u8; 32]>) -> bool {
    let fp: [u8; 32] = sha256(cert.as_ref());
    allowed.contains(&fp)
}

fn sha256(data: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).into()
}

#[derive(Debug)]
struct ServerVerifier {
    allowed: Option<HashSet<[u8; 32]>>, // None = pairing mode (accept any)
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for ServerVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        match &self.allowed {
            None => Ok(ServerCertVerified::assertion()),
            Some(allowed) => {
                if matches_fp(end_entity, allowed) {
                    Ok(ServerCertVerified::assertion())
                } else {
                    Err(TlsError::General(
                        "MIRRORA Link: server certificate is not pinned".into(),
                    ))
                }
            }
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

#[derive(Debug)]
struct ClientVerifier {
    allowed: Option<HashSet<[u8; 32]>>, // None = pairing mode (accept any)
    algorithms: WebPkiSupportedAlgorithms,
}

impl ClientCertVerifier for ClientVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, TlsError> {
        match &self.allowed {
            None => Ok(ClientCertVerified::assertion()),
            Some(allowed) => {
                if matches_fp(end_entity, allowed) {
                    Ok(ClientCertVerified::assertion())
                } else {
                    Err(TlsError::General(
                        "MIRRORA Link: client certificate is not trusted".into(),
                    ))
                }
            }
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }

    fn client_auth_mandatory(&self) -> bool {
        true
    }
}

fn allowed_set(mode: VerifyMode) -> Option<HashSet<[u8; 32]>> {
    match mode {
        VerifyMode::Pairing => None,
        VerifyMode::Pinned(fp) => Some(HashSet::from([fp])),
        VerifyMode::PinnedAny(set) => Some(set),
    }
}

/// Build a TLS 1.3 server config that requests a mandatory client certificate.
pub fn server_config(
    identity: &DeviceIdentity,
    mode: VerifyMode,
) -> Result<Arc<rustls::ServerConfig>, NetError> {
    let p = provider();
    let verifier = ClientVerifier {
        allowed: allowed_set(mode),
        algorithms: p.signature_verification_algorithms,
    };
    let (certs, key) = cert_key(identity);
    let mut config = rustls::ServerConfig::builder_with_provider(p)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(NetError::Tls)?
        .with_client_cert_verifier(Arc::new(verifier))
        .with_single_cert(certs, key)
        .map_err(|e| {
            NetError::Identity(format!("Unable to load local identity certificate: {e}"))
        })?;
    config.alpn_protocols = crate::alpn();
    config.max_early_data_size = 0;
    Ok(Arc::new(config))
}

/// Build a TLS 1.3 client config that presents this device's certificate and pins the server.
pub fn client_config(
    identity: &DeviceIdentity,
    mode: VerifyMode,
) -> Result<Arc<rustls::ClientConfig>, NetError> {
    let p = provider();
    let verifier = ServerVerifier {
        allowed: allowed_set(mode),
        algorithms: p.signature_verification_algorithms,
    };
    let (certs, key) = cert_key(identity);
    let mut config = rustls::ClientConfig::builder_with_provider(p)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(NetError::Tls)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_client_auth_cert(certs, key)
        .map_err(|e| {
            NetError::Identity(format!("Unable to load local identity certificate: {e}"))
        })?;
    config.alpn_protocols = crate::alpn();
    config.enable_early_data = false;
    Ok(Arc::new(config))
}

/// Connect and complete a TLS 1.3 handshake with timeout.
pub async fn connect_tls(
    addr: SocketAddr,
    identity: &DeviceIdentity,
    mode: VerifyMode,
) -> Result<ClientStream, NetError> {
    let config = client_config(identity, mode)?;
    let connector = TlsConnector::from(config);
    let tcp = match tokio::time::timeout(HANDSHAKE_TIMEOUT, TcpStream::connect(addr)).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return Err(NetError::Io(e)),
        Err(_) => return Err(NetError::Timeout),
    };
    let _ = tcp.set_nodelay(true);
    let server_name = ServerName::try_from(SERVER_NAME)
        .map_err(|_| NetError::InvalidEndpoint("Invalid TLS server name.".into()))?;
    match tokio::time::timeout(HANDSHAKE_TIMEOUT, connector.connect(server_name, tcp)).await {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(e)) => Err(NetError::Io(e)),
        Err(_) => Err(NetError::Timeout),
    }
}

/// Accept a TCP connection and complete a TLS 1.3 handshake with timeout.
pub async fn accept_tls(
    tcp: TcpStream,
    identity: &DeviceIdentity,
    mode: VerifyMode,
) -> Result<ServerStream, NetError> {
    let config = server_config(identity, mode)?;
    let acceptor = TlsAcceptor::from(config);
    let _ = tcp.set_nodelay(true);
    match tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(tcp)).await {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(e)) => Err(NetError::Io(e)),
        Err(_) => Err(NetError::Timeout),
    }
}

/// Helper for tests and callers that need the TCP listener type.
pub async fn bind(addr: &str) -> Result<TcpListener, NetError> {
    Ok(TcpListener::bind(addr).await?)
}

/// The peer certificate fingerprint of an already accepted TLS stream (server side).
pub fn accepted_peer_fingerprint(stream: &ServerStream) -> Option<String> {
    let (_, conn) = stream.get_ref();
    conn.peer_certificates()
        .and_then(|c| c.first())
        .map(|c| fingerprint_hex(c.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{read_frame, write_frame, DeviceIdentity, LinkMessage};
    use std::net::SocketAddr;
    use tokio::net::TcpListener;

    fn fp(id: &DeviceIdentity) -> [u8; 32] {
        id.fingerprint_bytes()
    }

    #[tokio::test]
    async fn pinned_mutual_tls_round_trip_and_unknown_client_rejected() {
        let server_id = DeviceIdentity::generate("server", "Server").unwrap();
        let client_id = DeviceIdentity::generate("client", "Client").unwrap();
        let stranger = DeviceIdentity::generate("stranger", "Stranger").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let trusted = HashSet::from([fp(&client_id)]);
        let srv = server_id.clone();
        let server_task = tokio::spawn(async move {
            // First connection: legit; second: stranger (must fail handshake); third: legit sharing.
            for i in 0..3 {
                let (tcp, _) = listener.accept().await.unwrap();
                let srv = srv.clone();
                let trusted = if i == 1 {
                    HashSet::from([fp(&DeviceIdentity::generate("x", "x").unwrap())])
                } else {
                    trusted.clone()
                };
                tokio::spawn(async move {
                    let mode = VerifyMode::PinnedAny(trusted);
                    if let Ok(mut stream) = crate::accept_tls(tcp, &srv, mode).await {
                        let _ =
                            write_frame(&mut stream, &LinkMessage::hello(&srv, "windows")).await;
                        if let Ok(LinkMessage::Ping { nonce }) = read_frame(&mut stream).await {
                            let _ = write_frame(&mut stream, &LinkMessage::Pong { nonce }).await;
                        }
                    }
                });
            }
        });

        // Legit client
        let mut c = crate::connect_tls(addr, &client_id, VerifyMode::Pinned(fp(&server_id)))
            .await
            .unwrap();
        assert_eq!(
            crate::peer_fingerprint(&c).as_deref(),
            Some(server_id.fingerprint.as_str())
        );
        match read_frame(&mut c).await.unwrap() {
            LinkMessage::Hello {
                device_id,
                platform,
                ..
            } => {
                assert_eq!(device_id, "server");
                assert_eq!(platform, "windows");
            }
            other => panic!("unexpected {other:?}"),
        }
        write_frame(&mut c, &LinkMessage::Ping { nonce: 42 })
            .await
            .unwrap();
        assert!(matches!(
            read_frame(&mut c).await.unwrap(),
            LinkMessage::Pong { nonce: 42 }
        ));

        // Stranger rejected during/after handshake (TLS 1.3 clients may only observe the
        // rejection when the server closes the connection after verifying the certificate).
        let stranger_rejected =
            match crate::connect_tls(addr, &stranger, VerifyMode::Pinned(fp(&server_id))).await {
                Err(_) => true,
                Ok(mut stream) => !matches!(
                    tokio::time::timeout(Duration::from_secs(3), crate::read_frame(&mut stream))
                        .await,
                    Ok(Ok(_))
                ),
            };
        assert!(stranger_rejected, "untrusted client must be rejected");

        // Client with wrong pinned server fingerprint must reject the server
        let wrong_pin = DeviceIdentity::generate("wrong", "Wrong").unwrap();
        let err = crate::connect_tls(addr, &client_id, VerifyMode::Pinned(fp(&wrong_pin))).await;
        assert!(err.is_err(), "wrong server pin must fail");

        server_task.abort();
    }

    #[tokio::test]
    async fn pairing_mode_accepts_unknown_certs_and_exposes_fingerprint() {
        let server_id = DeviceIdentity::generate("server", "Server").unwrap();
        let client_id = DeviceIdentity::generate("client", "Client").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = server_id.clone();
        let client_fp = client_id.fingerprint.clone();
        let t = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut s = crate::accept_tls(tcp, &srv, VerifyMode::Pairing)
                .await
                .unwrap();
            assert_eq!(
                accepted_peer_fingerprint(&s).as_deref(),
                Some(client_fp.as_str())
            );
            let _ = write_frame(
                &mut s,
                &LinkMessage::PairResponse {
                    ok: true,
                    error: None,
                    device_id: Some("server".into()),
                    name: Some("Server".into()),
                    platform: Some("windows".into()),
                    fingerprint: Some(srv.fingerprint.clone()),
                    capabilities: crate::DESKTOP_CAPABILITIES
                        .iter()
                        .map(|s| (*s).to_string())
                        .collect(),
                },
            )
            .await;
            tokio::time::sleep(Duration::from_millis(100)).await;
        });
        let mut c = crate::connect_tls(addr, &client_id, VerifyMode::Pairing)
            .await
            .unwrap();
        assert_eq!(
            crate::peer_fingerprint(&c).as_deref(),
            Some(server_id.fingerprint.as_str())
        );
        assert!(matches!(
            read_frame(&mut c).await.unwrap(),
            LinkMessage::PairResponse { ok: true, .. }
        ));
        t.await.unwrap();
    }
}
