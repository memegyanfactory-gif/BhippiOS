//! The phone server's TLS identity: a local certificate authority made once
//! per install, and a server certificate for this PC's LAN addresses signed
//! by it (see `docs/phone-mode-plan.md` §3).
//!
//! The CA carries X.509 name constraints: it can only vouch for private
//! IPv4 ranges and names under `.local`, so even a leaked key could not
//! impersonate a public site. Its key never leaves `<data>/phone/`. The
//! server certificate is made again when the addresses change or it is
//! within 30 days of expiring (397 days, inside Apple's limit for
//! user-trusted roots).

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    NameConstraints, SanType, SerialNumber,
};
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

const DAY: u64 = 24 * 60 * 60;
const CA_DAYS: u64 = 3650;
const LEAF_DAYS: u64 = 397;
const RENEW_BEFORE_DAYS: u64 = 30;

/// The certificates the server presents, and the CA a phone may install.
#[derive(Clone)]
pub struct Identity {
    pub ca_der: Vec<u8>,
    pub leaf_der: Vec<u8>,
    leaf_key_der: Vec<u8>,
    /// The addresses the server certificate names.
    pub ips: Vec<IpAddr>,
    /// SHA-256 of the server certificate, upper-case hex pairs joined by `:`.
    pub fingerprint: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct CaMeta {
    common_name: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct LeafMeta {
    ips: Vec<IpAddr>,
    host: String,
    /// Unix seconds.
    not_after: u64,
}

fn err(e: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

fn at(t: SystemTime) -> OffsetDateTime {
    let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    OffsetDateTime::from_unix_timestamp(secs as i64).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn unix(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The CA's parameters. Made the same way every time from its name, so a
/// saved CA key can sign new server certificates without parsing its cert.
fn ca_params(common_name: &str, now: SystemTime) -> CertificateParams {
    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, common_name);
    dn.push(DnType::OrganizationName, "Bhippi OS");
    params.distinguished_name = dn;
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params.not_before = at(now - Duration::from_secs(DAY));
    params.not_after = at(now + Duration::from_secs(CA_DAYS * DAY));
    let v4 = |a: [u8; 4], prefix| GeneralSubtree::IpAddress(CidrSubnet::from_v4_prefix(a, prefix));
    params.name_constraints = Some(NameConstraints {
        permitted_subtrees: vec![
            v4([10, 0, 0, 0], 8),
            v4([172, 16, 0, 0], 12),
            v4([192, 168, 0, 0], 16),
            v4([169, 254, 0, 0], 16),
            v4([127, 0, 0, 0], 8),
            GeneralSubtree::DnsName("local".into()),
            GeneralSubtree::DnsName("localhost".into()),
        ],
        excluded_subtrees: Vec::new(),
    });
    params
}

fn random_serial() -> SerialNumber {
    let mut bytes = [0u8; 16];
    crate::pairing::fill_random(&mut bytes);
    bytes[0] &= 0x7f;
    SerialNumber::from_slice(&bytes)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    digest.as_ref().iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// A host name for the PC in `.local`: letters, digits and dashes.
pub fn local_host_name(pc_name: &str) -> String {
    let mut name: String = pc_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    name = name.trim_matches('-').to_string();
    if name.is_empty() {
        name = "bhippi".into();
    }
    name.truncate(40);
    format!("{name}.local")
}

impl Identity {
    /// Loads the CA and server certificate from `dir`, making whatever is
    /// missing, stale or for other addresses.
    pub fn load_or_create(
        dir: &Path,
        pc_name: &str,
        ips: &[IpAddr],
        now: SystemTime,
    ) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = |name: &str| -> PathBuf { dir.join(name) };
        let common_name = format!("Bhippi OS local CA ({pc_name})");

        // The CA: kept for as long as its files are there.
        let (ca_key, ca_der, ca_name) = match (
            std::fs::read_to_string(path("ca.key.pem")),
            std::fs::read(path("ca.cer")),
            std::fs::read_to_string(path("ca.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<CaMeta>(&t).ok()),
        ) {
            (Ok(pem), Ok(der), Some(meta)) => {
                (KeyPair::from_pem(&pem).map_err(err)?, der, meta.common_name)
            }
            _ => {
                let key = KeyPair::generate().map_err(err)?;
                let mut params = ca_params(&common_name, now);
                params.serial_number = Some(random_serial());
                let cert = params.self_signed(&key).map_err(err)?;
                std::fs::write(path("ca.key.pem"), key.serialize_pem())?;
                std::fs::write(path("ca.cer"), cert.der().as_ref())?;
                let meta = CaMeta { common_name: common_name.clone() };
                std::fs::write(path("ca.json"), serde_json::to_string(&meta).map_err(err)?)?;
                // A new CA invalidates any old server certificate.
                let _ = std::fs::remove_file(path("leaf.json"));
                (key, cert.der().to_vec(), common_name)
            }
        };

        let mut wanted: Vec<IpAddr> = ips.to_vec();
        wanted.sort();
        wanted.dedup();
        let host = local_host_name(pc_name);
        let meta = std::fs::read_to_string(path("leaf.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<LeafMeta>(&t).ok());
        let fresh = meta.as_ref().is_some_and(|m| {
            wanted.iter().all(|ip| m.ips.contains(ip))
                && m.host == host
                && m.not_after > unix(now) + RENEW_BEFORE_DAYS * DAY
        });
        let leaf = match (
            fresh,
            std::fs::read(path("leaf.cer")),
            std::fs::read_to_string(path("leaf.key.pem")),
        ) {
            (true, Ok(der), Ok(pem)) => {
                let key = KeyPair::from_pem(&pem).map_err(err)?;
                Some((der, key.serialize_der(), meta.map(|m| m.ips).unwrap_or_default()))
            }
            _ => None,
        };
        let (leaf_der, leaf_key_der, leaf_ips) = match leaf {
            Some(found) => found,
            None => {
                let key = KeyPair::generate().map_err(err)?;
                let mut params = CertificateParams::default();
                let mut dn = DistinguishedName::new();
                dn.push(DnType::CommonName, format!("Bhippi OS phone server ({pc_name})"));
                params.distinguished_name = dn;
                params.subject_alt_names =
                    wanted.iter().map(|ip| SanType::IpAddress(*ip)).collect();
                params
                    .subject_alt_names
                    .push(SanType::DnsName(host.clone().try_into().map_err(err)?));
                params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
                params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
                params.use_authority_key_identifier_extension = true;
                params.serial_number = Some(random_serial());
                params.not_before = at(now - Duration::from_secs(DAY));
                let not_after = now + Duration::from_secs(LEAF_DAYS * DAY);
                params.not_after = at(not_after);
                let issuer = Issuer::new(ca_params(&ca_name, now), &ca_key);
                let cert = params.signed_by(&key, &issuer).map_err(err)?;
                std::fs::write(path("leaf.key.pem"), key.serialize_pem())?;
                std::fs::write(path("leaf.cer"), cert.der().as_ref())?;
                let meta = LeafMeta { ips: wanted.clone(), host, not_after: unix(not_after) };
                std::fs::write(path("leaf.json"), serde_json::to_string(&meta).map_err(err)?)?;
                (cert.der().to_vec(), key.serialize_der(), wanted.clone())
            }
        };
        let fingerprint = sha256_hex(&leaf_der);
        Ok(Self { ca_der, leaf_der, leaf_key_der, ips: leaf_ips, fingerprint })
    }

    /// The first eight bytes of the fingerprint, for the QR and the screens.
    pub fn short_fingerprint(&self) -> String {
        self.fingerprint.split(':').take(8).collect::<Vec<_>>().join(":")
    }

    /// The rustls configuration serving the server certificate and the CA.
    pub fn server_config(&self) -> std::io::Result<Arc<ServerConfig>> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let chain = vec![
            CertificateDer::from(self.leaf_der.clone()),
            CertificateDer::from(self.ca_der.clone()),
        ];
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.leaf_key_der.clone()));
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(err)?
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .map_err(err)?;
        Ok(Arc::new(config))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!("bhippi-phone-tls-{}", uuid::Uuid::new_v4().simple()))
    }

    #[test]
    fn makes_a_constrained_ca_and_a_server_cert_that_chains_to_it() {
        let dir = temp();
        let ips: Vec<IpAddr> = vec!["192.168.1.23".parse().unwrap(), "127.0.0.1".parse().unwrap()];
        let now = SystemTime::now();
        let id = Identity::load_or_create(&dir, "DESKTOP-ABC", &ips, now).unwrap();
        assert!(id.server_config().is_ok());
        assert_eq!(id.fingerprint.split(':').count(), 32);
        assert_eq!(id.short_fingerprint().split(':').count(), 8);

        // A client trusting only the CA accepts the server certificate for
        // the LAN address (the chain verifies, constraints included).
        let mut roots = rustls::RootCertStore::empty();
        roots.add(CertificateDer::from(id.ca_der.clone())).unwrap();
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let verifier =
            rustls::client::WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider)
                .build()
                .unwrap();
        use rustls::client::danger::ServerCertVerifier;
        let name = rustls::pki_types::ServerName::try_from("192.168.1.23").unwrap();
        let ok = verifier.verify_server_cert(
            &CertificateDer::from(id.leaf_der.clone()),
            &[],
            &name,
            &[],
            rustls::pki_types::UnixTime::now(),
        );
        assert!(ok.is_ok(), "{ok:?}");
        let other = rustls::pki_types::ServerName::try_from("192.168.1.99").unwrap();
        assert!(
            verifier
                .verify_server_cert(
                    &CertificateDer::from(id.leaf_der.clone()),
                    &[],
                    &other,
                    &[],
                    rustls::pki_types::UnixTime::now(),
                )
                .is_err()
        );

        // Loading again keeps both; a new address makes a new server cert
        // under the same CA.
        let again = Identity::load_or_create(&dir, "DESKTOP-ABC", &ips, now).unwrap();
        assert_eq!(again.fingerprint, id.fingerprint);
        assert_eq!(again.ca_der, id.ca_der);
        let moved: Vec<IpAddr> = vec!["10.0.0.7".parse().unwrap()];
        let renewed = Identity::load_or_create(&dir, "DESKTOP-ABC", &moved, now).unwrap();
        assert_ne!(renewed.fingerprint, id.fingerprint);
        assert_eq!(renewed.ca_der, id.ca_der);
        assert!(renewed.ips.contains(&moved[0]));

        // Close to expiry, it is renewed too.
        let later = now + Duration::from_secs((LEAF_DAYS - 10) * DAY);
        let late = Identity::load_or_create(&dir, "DESKTOP-ABC", &moved, later).unwrap();
        assert_ne!(late.fingerprint, renewed.fingerprint);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_names_are_tidy() {
        assert_eq!(local_host_name("DESKTOP-ABC 12"), "desktop-abc-12.local");
        assert_eq!(local_host_name("  "), "bhippi.local");
        assert_eq!(local_host_name("Ünïcode"), "n-code.local");
    }
}
