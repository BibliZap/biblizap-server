use std::net::{IpAddr, SocketAddr};

use actix_web::HttpRequest;

use super::{CountryCode, GeoIpError, lookup_country};

fn parse_ip_token(raw: &str) -> Option<IpAddr> {
    raw.parse::<IpAddr>()
        .ok()
        .or_else(|| raw.parse::<SocketAddr>().ok().map(|addr| addr.ip()))
        .map(|ip| ip.to_canonical())
}

fn single_token(s: &str) -> Option<&str> {
    let trimmed = s.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn rightmost_csv_token(s: &str) -> Option<&str> {
    s.rsplit(',').map(str::trim).find(|t| !t.is_empty())
}

fn parse_header_with(
    req: &HttpRequest,
    header: &'static str,
    extract_token: fn(&str) -> Option<&str>,
) -> Result<Option<IpAddr>, GeoIpError> {
    let Some(raw_val) = req.headers().get_all(header).last() else {
        return Ok(None);
    };
    let s = raw_val
        .to_str()
        .map_err(|_| GeoIpError::InvalidHeader { header })?;
    let Some(token) = extract_token(s) else {
        return Ok(None);
    };

    parse_ip_token(token)
        .map(Some)
        .ok_or(GeoIpError::InvalidHeader { header })
}

/// Extracts the client's IP address, trusting proxy headers only on loopback connections.
pub fn extract_client_ip(req: &HttpRequest) -> Result<Option<IpAddr>, GeoIpError> {
    let Some(peer) = req.peer_addr() else {
        return Ok(None);
    };
    let peer_ip = peer.ip().to_canonical();
    if !peer_ip.is_loopback() {
        return Ok(Some(peer_ip));
    }

    // Prefer X-Real-IP (overwritten by Nginx) over X-Forwarded-For (which may carry client-spoofed prefixes).
    if let Some(ip) = parse_header_with(req, "X-Real-IP", single_token)? {
        return Ok(Some(ip));
    }

    if let Some(ip) = parse_header_with(req, "X-Forwarded-For", rightmost_csv_token)? {
        return Ok(Some(ip));
    }

    Ok(Some(peer_ip))
}

/// Resolves the incoming request's approximate country code without retaining the IP address.
pub fn request_country(req: &HttpRequest) -> Result<Option<CountryCode>, GeoIpError> {
    match extract_client_ip(req)? {
        Some(ip) => lookup_country(ip),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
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
}
