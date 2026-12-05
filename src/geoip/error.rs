#[derive(Debug, thiserror::Error)]
pub enum GeoIpError {
    #[error("GeoIP database lookup failed: {0}")]
    Database(#[from] maxminddb::MaxMindDbError),
    #[error("invalid country code in GeoIP database: '{0}'")]
    InvalidCountryCode(String),
    #[error("invalid IP address in '{header}' header")]
    InvalidHeader { header: &'static str },
}
