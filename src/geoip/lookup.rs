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
mod tests {
    use std::net::IpAddr;

    use super::{CountryCode, decode_embedded_mmdb, is_routable_ip, lookup_country};

    #[test]
    fn embedded_mmdb_decompresses_with_valid_header() {
        let decompressed = decode_embedded_mmdb();
        assert!(!decompressed.is_empty());
        assert_eq!(
            decompressed.capacity(),
            decompressed.len(),
            "decompression should pre-allocate exact frame size without slack"
        );
        let marker = b"\xab\xcd\xefMaxMind.com";
        assert!(
            decompressed.windows(marker.len()).any(|w| w == marker),
            "decompressed payload must contain MaxMind MMDB metadata marker"
        );
    }

    #[test]
    fn routable_ip_filters_non_public_addresses() {
        for non_routable in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.1.1",
            "0.0.0.0",
            "224.0.0.1",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "ff02::1",
        ] {
            let ip: IpAddr = non_routable.parse().unwrap();
            assert!(!is_routable_ip(ip), "{ip} should be non-routable");
            assert_eq!(lookup_country(ip).unwrap(), None);
        }
    }

    #[test]
    fn lookup_country_resolves_ipv4_ipv6_and_mapped_ipv6() {
        let v4: IpAddr = "8.8.8.8".parse().unwrap();
        let mapped_v6: IpAddr = "::ffff:8.8.8.8".parse().unwrap();
        let v6: IpAddr = "2001:4860:4860::8888".parse().unwrap();
        let mapped_loopback: IpAddr = "::ffff:127.0.0.1".parse().unwrap();

        let us = CountryCode::parse("US");
        assert_eq!(lookup_country(v4).unwrap(), us);
        assert_eq!(lookup_country(mapped_v6).unwrap(), us);
        assert_eq!(lookup_country(v6).unwrap(), us);
        assert_eq!(lookup_country(mapped_loopback).unwrap(), None);
    }
}
