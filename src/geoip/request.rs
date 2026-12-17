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
mod test;
