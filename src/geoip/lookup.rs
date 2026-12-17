use std::net::IpAddr;
use std::sync::LazyLock;

use maxminddb::{Reader, geoip2};

use super::{CountryCode, GeoIpError};

/// `zstd`-compressed MaxMind-compatible MMDB (`user-country.mmdb`, IPv4 + IPv6).
const EMBEDDED_COUNTRY_MMDB_ZST: &[u8] = include_bytes!("../../data/user-country.mmdb.zst");

static COUNTRY_READER: LazyLock<Reader<Vec<u8>>> = LazyLock::new(load_embedded_reader);

/// Decompresses the embedded `.mmdb.zst` payload with exact frame-size pre-allocation.
fn decode_embedded_mmdb() -> Vec<u8> {
    // Reading the frame content size avoids `zstd::decode_all`'s doubling reallocations;
    // when absent (e.g. streamed frames), 3x clears the ~2.45x MMDB ratio in one allocation.
    let capacity = zstd::zstd_safe::get_frame_content_size(EMBEDDED_COUNTRY_MMDB_ZST)
        .ok()
        .flatten()
        .and_then(|size| usize::try_from(size).ok())
        .unwrap_or(EMBEDDED_COUNTRY_MMDB_ZST.len().saturating_mul(3));
    let mut mmdb_bytes = Vec::with_capacity(capacity);
    zstd::stream::copy_decode(EMBEDDED_COUNTRY_MMDB_ZST, &mut mmdb_bytes)
        .expect("embedded GeoIP database must decode");
    mmdb_bytes.shrink_to_fit();
    mmdb_bytes
}

fn load_embedded_reader() -> Reader<Vec<u8>> {
    Reader::from_source(decode_embedded_mmdb())
        .expect("embedded GeoIP database must be a valid MMDB")
}

fn is_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !v4.is_private()
                && !v4.is_loopback()
                && !v4.is_link_local()
                && !v4.is_broadcast()
                && !v4.is_documentation()
                && !v4.is_unspecified()
                && !v4.is_multicast()
        }
        IpAddr::V6(v6) => {
            !v6.is_loopback()
                && !v6.is_unspecified()
                && !v6.is_multicast()
                && !v6.is_unique_local()
                && !v6.is_unicast_link_local()
        }
    }
}

fn lookup_country_in_reader(
    reader: &Reader<Vec<u8>>,
    ip: IpAddr,
) -> Result<Option<CountryCode>, GeoIpError> {
    let canonical = ip.to_canonical();
    if !is_routable_ip(canonical) {
        return Ok(None);
    }

    let result = reader.lookup(canonical)?;
    let Some(record) = result.decode::<geoip2::Country>()? else {
        return Ok(None);
    };
    let Some(iso_code) = record
        .country
        .iso_code
        .or(record.registered_country.iso_code)
    else {
        return Ok(None);
    };

    CountryCode::parse(iso_code)
        .map(Some)
        .ok_or_else(|| GeoIpError::InvalidCountryCode(iso_code.to_owned()))
}

/// Eagerly initializes the embedded GeoIP database reader.
pub fn init() {
    let _ = &*COUNTRY_READER;
}

/// Resolves an IPv4 or IPv6 address to a 2-letter country code using the embedded GeoIP database.
pub fn lookup_country(ip: IpAddr) -> Result<Option<CountryCode>, GeoIpError> {
    lookup_country_in_reader(&COUNTRY_READER, ip)
}

#[cfg(test)]
mod test;
