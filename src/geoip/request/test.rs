use std::net::IpAddr;

use actix_web::test::TestRequest;

use super::{CountryCode, GeoIpError, extract_client_ip, request_country};

#[test]
fn non_loopback_peer_ignores_proxy_headers() {
    let req = TestRequest::default()
        .peer_addr("198.51.100.10:44321".parse().unwrap())
        .insert_header(("X-Real-IP", "not-an-ip"))
        .insert_header(("X-Forwarded-For", "8.8.4.4"))
        .to_http_request();

    assert_eq!(
        extract_client_ip(&req).unwrap(),
        Some("198.51.100.10".parse::<IpAddr>().unwrap())
    );
}

#[test]
fn loopback_peer_prefers_x_real_ip_and_handles_mapped_v6() {
    let req = TestRequest::default()
        .peer_addr("[::ffff:127.0.0.1]:50000".parse().unwrap())
        .insert_header(("X-Forwarded-For", "1.1.1.1, 9.9.9.9"))
        .insert_header(("X-Real-IP", "8.8.8.8"))
        .to_http_request();

    assert_eq!(
        extract_client_ip(&req).unwrap(),
        Some("8.8.8.8".parse::<IpAddr>().unwrap())
    );
    assert_eq!(request_country(&req).unwrap(), CountryCode::parse("US"));
}

#[test]
fn loopback_peer_uses_rightmost_x_forwarded_for_and_strips_ports() {
    let req = TestRequest::default()
        .peer_addr("127.0.0.1:50000".parse().unwrap())
        .insert_header(("X-Forwarded-For", "1.2.3.4, [2001:4860:4860::8888]:443"))
        .to_http_request();

    assert_eq!(
        extract_client_ip(&req).unwrap(),
        Some("2001:4860:4860::8888".parse::<IpAddr>().unwrap())
    );
    assert_eq!(request_country(&req).unwrap(), CountryCode::parse("US"));
}

#[test]
fn loopback_peer_uses_last_x_forwarded_for_header_when_repeated() {
    let req = TestRequest::default()
        .peer_addr("127.0.0.1:50000".parse().unwrap())
        .append_header(("X-Forwarded-For", "1.2.3.4"))
        .append_header(("X-Forwarded-For", "8.8.8.8"))
        .to_http_request();

    assert_eq!(
        extract_client_ip(&req).unwrap(),
        Some("8.8.8.8".parse::<IpAddr>().unwrap())
    );
}

#[test]
fn missing_peer_addr_returns_ok_none() {
    let req = TestRequest::default()
        .insert_header(("X-Real-IP", "8.8.8.8"))
        .to_http_request();

    assert_eq!(extract_client_ip(&req).unwrap(), None);
    assert_eq!(request_country(&req).unwrap(), None);
}

#[test]
fn loopback_without_proxy_headers_returns_ok_none_country() {
    let req = TestRequest::default()
        .peer_addr("127.0.0.1:50000".parse().unwrap())
        .to_http_request();

    assert_eq!(
        extract_client_ip(&req).unwrap(),
        Some("127.0.0.1".parse::<IpAddr>().unwrap())
    );
    assert_eq!(request_country(&req).unwrap(), None);
}

#[test]
fn invalid_proxy_header_on_loopback_returns_error() {
    let bad_real_ip = TestRequest::default()
        .peer_addr("127.0.0.1:50000".parse().unwrap())
        .insert_header(("X-Real-IP", "not-an-ip"))
        .to_http_request();
    assert!(matches!(
        extract_client_ip(&bad_real_ip),
        Err(GeoIpError::InvalidHeader {
            header: "X-Real-IP"
        })
    ));

    let bad_xff = TestRequest::default()
        .peer_addr("127.0.0.1:50000".parse().unwrap())
        .insert_header(("X-Forwarded-For", "8.8.8.8, garbage"))
        .to_http_request();
    assert!(matches!(
        extract_client_ip(&bad_xff),
        Err(GeoIpError::InvalidHeader {
            header: "X-Forwarded-For"
        })
    ));
}
