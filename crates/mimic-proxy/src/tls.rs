use crate::error::ProxyError;
use mimic_core::strip_ipv6_brackets;
use rustls::{ClientConfig, RootCertStore};
use rustls_pki_types::{CertificateDer, ServerName};
use std::net::IpAddr;
use std::sync::Arc;

#[allow(deprecated)]
pub(crate) fn build_client_config(
    extra_root_certs: &[CertificateDer<'static>],
    alpn_protocols: Vec<Vec<u8>>,
) -> Result<Arc<ClientConfig>, ProxyError> {
    let mut root_store = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };

    for cert in extra_root_certs {
        root_store
            .add(cert.clone())
            .map_err(|err| ProxyError::Tls(format!("invalid extra root certificate: {err}")))?;
    }

    let mut config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|err| ProxyError::Tls(format!("tls protocol config failed: {err}")))?
            .with_root_certificates(root_store)
            .with_no_client_auth();

    config.alpn_protocols = alpn_protocols;
    Ok(Arc::new(config))
}

pub(crate) fn server_name_from_host(host: &str) -> Result<ServerName<'static>, ProxyError> {
    let clean = strip_ipv6_brackets(host.trim());
    if clean.is_empty() {
        return Err(ProxyError::Tls("empty server host".to_string()));
    }
    if let Ok(ip) = clean.parse::<IpAddr>() {
        return Ok(ServerName::IpAddress(ip.into()));
    }
    ServerName::try_from(clean.to_string())
        .map_err(|err| ProxyError::Tls(format!("invalid tls server name '{clean}': {err}")))
}
