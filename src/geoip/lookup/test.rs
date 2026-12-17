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
