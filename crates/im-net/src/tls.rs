use crate::{connector::endpoint_parts, Channel};
use anyhow::{anyhow, ensure, Result};
use im_wire::Token;
use rustls::{
    client::danger::{
        HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
    },
    crypto::{ring, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime},
    ClientConfig, ClientConnection, DigitallySignedStruct, ServerConfig,
    ServerConnection, SignatureScheme, StreamOwned,
};
use sha2::{Digest, Sha256};
use std::{
    net::{TcpStream, ToSocketAddrs},
    sync::Arc,
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
struct PinnedCertificate {
    pin: Token,
}

impl ServerCertVerifier for PinnedCertificate {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let actual: [u8; 32] = Sha256::digest(end_entity.as_ref()).into();
        if actual != self.pin.0 {
            return Err(rustls::Error::General(
                "certificate pin mismatch".into(),
            ));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            signature,
            &ring::default_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            signature,
            &ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn set_timeouts(stream: &TcpStream) -> Result<()> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    Ok(())
}

pub(crate) fn connect(
    endpoint: &str,
    pin: Token,
) -> Result<Box<dyn Channel>> {
    let (host, port) = endpoint_parts(endpoint)?;
    let name = ServerName::try_from(host.to_owned())
        .map_err(|_| anyhow!("invalid endpoint"))?;
    let addresses = (host, port)
        .to_socket_addrs()
        .map_err(|_| anyhow!("endpoint resolution failed"))?;
    let mut socket = None;
    for address in addresses {
        if let Ok(stream) = TcpStream::connect_timeout(&address, TIMEOUT) {
            socket = Some(stream);
            break;
        }
    }
    let socket = socket.ok_or_else(|| anyhow!("connection failed"))?;
    set_timeouts(&socket).map_err(|_| anyhow!("connection failed"))?;
    let config = ClientConfig::builder_with_provider(Arc::new(
        ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(PinnedCertificate { pin }))
    .with_no_client_auth();
    let connection = ClientConnection::new(Arc::new(config), name)?;
    let mut stream = StreamOwned::new(connection, socket);
    while stream.conn.is_handshaking() {
        stream
            .conn
            .complete_io(&mut stream.sock)
            .map_err(|_| anyhow!("TLS handshake failed"))?;
    }
    Ok(Box::new(stream))
}

pub fn server_config(
    cert_der: Vec<u8>,
    key_der: Vec<u8>,
) -> Result<Arc<ServerConfig>> {
    ensure!(!cert_der.is_empty(), "invalid TLS certificate");
    let key = PrivateKeyDer::try_from(key_der)
        .map_err(|_| anyhow!("invalid TLS private key"))?;
    let config = ServerConfig::builder_with_provider(Arc::new(
        ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(vec![CertificateDer::from(cert_der)], key)
    .map_err(|_| anyhow!("invalid TLS server configuration"))?;
    Ok(Arc::new(config))
}

pub fn accept(
    stream: TcpStream,
    config: Arc<ServerConfig>,
) -> Result<StreamOwned<ServerConnection, TcpStream>> {
    set_timeouts(&stream)?;
    let connection = ServerConnection::new(config)?;
    let mut stream = StreamOwned::new(connection, stream);
    while stream.conn.is_handshaking() {
        stream
            .conn
            .complete_io(&mut stream.sock)
            .map_err(|_| anyhow!("TLS handshake failed"))?;
    }
    Ok(stream)
}
