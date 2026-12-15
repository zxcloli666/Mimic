use crate::error::ProxyError;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use mimic_core::{has_control_chars, strip_ipv6_brackets};
use rcgen::{
    BasicConstraints, Certificate, CertificateParams, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose, SanType,
};
use rustls::ServerConfig;
use rustls::crypto::ring::sign::any_supported_type;
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, RwLock};

const MAX_CACHED_LEAF_CERTS: usize = 1024;

pub struct ProfileCa {
    ca_cert: Certificate,
    ca_key: KeyPair,
    spki_b64: String,
    leaf_cache: RwLock<HashMap<String, Arc<CertifiedKey>>>,
}

impl ProfileCa {
    pub fn generate() -> Result<Self, ProxyError> {
        let ca_key = KeyPair::generate()
            .map_err(|err| ProxyError::Cert(format!("ca key generation failed: {err}")))?;

        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, "Mimic Profile CA");
        dn.push(DnType::OrganizationName, "Mimic");

        let mut params = CertificateParams::default();
        params.distinguished_name = dn;
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        params.use_authority_key_identifier_extension = true;

        let ca_cert = params
            .self_signed(&ca_key)
            .map_err(|err| ProxyError::Cert(format!("ca self-sign failed: {err}")))?;

        let spki_der = ca_key.public_key_der();
        let digest = Sha256::digest(&spki_der);
        let spki_b64 = BASE64.encode(digest);

        Ok(Self {
            ca_cert,
            ca_key,
            spki_b64,
            leaf_cache: RwLock::new(HashMap::new()),
        })
    }

    pub fn spki_sha256_base64(&self) -> String {
        self.spki_b64.clone()
    }

    pub fn ca_der(&self) -> CertificateDer<'static> {
        self.ca_cert.der().clone()
    }

    #[allow(deprecated)]
    pub fn server_config_for_host(&self, host: &str) -> Result<Arc<ServerConfig>, ProxyError> {
        let key = self.get_or_issue_leaf(host)?;
        let mut config =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|err| ProxyError::Tls(format!("server tls version config failed: {err}")))?
                .with_no_client_auth()
                .with_cert_resolver(Arc::new(StaticCertResolver(key)));

        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(config))
    }

    pub(crate) fn get_or_issue_leaf(&self, host: &str) -> Result<Arc<CertifiedKey>, ProxyError> {
        let normalized = normalize_cert_host(host)?;

        if let Ok(cache) = self.leaf_cache.read()
            && let Some(existing) = cache.get(&normalized)
        {
            return Ok(Arc::clone(existing));
        }

        let issued = Arc::new(self.issue_leaf(&normalized)?);

        if let Ok(mut cache) = self.leaf_cache.write() {
            if cache.len() >= MAX_CACHED_LEAF_CERTS {
                cache.clear();
            }
            cache.insert(normalized, Arc::clone(&issued));
        }

        Ok(issued)
    }

    fn issue_leaf(&self, host: &str) -> Result<CertifiedKey, ProxyError> {
        let leaf_key = KeyPair::generate()
            .map_err(|err| ProxyError::Cert(format!("leaf key generation failed: {err}")))?;

        let san = match host.parse::<IpAddr>() {
            Ok(ip) => SanType::IpAddress(ip),
            Err(_) => SanType::DnsName(
                host.try_into()
                    .map_err(|err| ProxyError::Cert(format!("invalid dns san '{host}': {err}")))?,
            ),
        };

        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, host);

        let mut params = CertificateParams::default();
        params.distinguished_name = dn;
        params.subject_alt_names = vec![san];
        params.is_ca = IsCa::NoCa;
        params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;

        let leaf_cert = params
            .signed_by(&leaf_key, &self.ca_cert, &self.ca_key)
            .map_err(|err| ProxyError::Cert(format!("leaf sign failed for '{host}': {err}")))?;

        let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));
        let signing_key = any_supported_type(&key_der)
            .map_err(|err| ProxyError::Cert(format!("leaf signing key load failed: {err}")))?;

        let chain = vec![leaf_cert.der().clone(), self.ca_cert.der().clone()];
        Ok(CertifiedKey::new(chain, signing_key))
    }
}

fn normalize_cert_host(raw: &str) -> Result<String, ProxyError> {
    if has_control_chars(raw) {
        return Err(ProxyError::Cert(
            "certificate host contains control characters".to_string(),
        ));
    }
    let trimmed = strip_ipv6_brackets(raw.trim());
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return Err(ProxyError::Cert("certificate host is empty".to_string()));
    }
    Ok(trimmed.to_ascii_lowercase())
}

#[derive(Debug)]
struct StaticCertResolver(Arc<CertifiedKey>);

impl ResolvesServerCert for StaticCertResolver {
    fn resolve(&self, _client_hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(Arc::clone(&self.0))
    }
}
