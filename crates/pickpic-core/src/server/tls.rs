//! Encryption with a server that may have signed its certificate itself.

use super::Problem;
use anyhow::{anyhow, bail, Result};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::WebPkiServerVerifier;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
    StreamOwned,
};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

/// All its connections share their sessions. Servers insist on that to know that
/// the connection for data comes from the one who has logged in.
pub struct Client {
    config: Arc<ClientConfig>,
    name: ServerName<'static>,
    check: Arc<Check>,
}

/// Accepts what a known authority has signed, or the user has confirmed.
#[derive(Debug)]
struct Check {
    known: Arc<WebPkiServerVerifier>,
    confirmed: String,
    /// The fingerprint of a certificate that was not accepted.
    refused: Mutex<Option<String>>,
}

fn fingerprint(certificate: &CertificateDer) -> String {
    let hash = ring::digest::digest(&ring::digest::SHA256, certificate);
    let digits: Vec<String> = hash.as_ref().iter().map(|byte| format!("{byte:02X}")).collect();
    digits.join(":")
}

impl ServerCertVerifier for Check {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer,
        intermediates: &[CertificateDer],
        name: &ServerName,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let known = self.known.verify_server_cert(certificate, intermediates, name, ocsp, now);
        let Err(reason) = known else { return known };
        let found = fingerprint(certificate);
        if found == self.confirmed {
            return Ok(ServerCertVerified::assertion());
        }
        log::info!("the certificate is not signed by a known authority: {reason}");
        *self.refused.lock().unwrap() = Some(found);
        Err(Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure))
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.known.verify_tls12_signature(message, certificate, signature)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.known.verify_tls13_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.known.supported_verify_schemes()
    }
}

impl Client {
    pub fn new(host: &str, confirmed: &str) -> Result<Self> {
        let provider = crate::upload::crypto();
        let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        let known = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone()).build()?;
        let check = Arc::new(Check { known, confirmed: confirmed.trim().to_owned(), refused: Mutex::default() });
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(check.clone())
            .with_no_client_auth();
        let name = ServerName::try_from(host.to_owned()).map_err(|e| anyhow!("{host}: {e}"))?;
        Ok(Self { config: Arc::new(config), name, check })
    }

    pub fn wrap(&self, stream: TcpStream) -> Result<StreamOwned<ClientConnection, TcpStream>> {
        let connection = ClientConnection::new(self.config.clone(), self.name.clone())?;
        let mut stream = StreamOwned::new(connection, stream);
        while stream.conn.is_handshaking() {
            if let Err(e) = stream.conn.complete_io(&mut stream.sock) {
                if let Some(fingerprint) = self.check.refused.lock().unwrap().take() {
                    let changed = !self.check.confirmed.is_empty();
                    bail!(Problem::Identity { fingerprint, changed });
                }
                return Err(e.into());
            }
        }
        Ok(stream)
    }
}
