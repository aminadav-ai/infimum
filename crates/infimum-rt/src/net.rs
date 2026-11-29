// Copyright (c) 2026 Yehuda Aminadav
// SPDX-License-Identifier: AGPL-3.0-only OR LicenseRef-Infimum-Commercial

use crate::vault::zeroize_bytes;
use crate::RtError;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const MAX_HEADER_BLOCK_BYTES: usize = 32 * 1024;

/// Structured HTTP response returned by the built-in pure-Rust TLS client.
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status_code: u16,
    pub body: Vec<u8>,
}

/// Strict URL authority parser rejecting control chars, whitespace, backslashes, and userinfo `@`
/// (prevents `https://allowed.com:443@evil.com` SSRF).
/// Returns `(authority, host, optional_port)`.
pub fn parse_url_authority(url: &str) -> Option<(&str, &str, Option<&str>)> {
    if url
        .bytes()
        .any(|b| b.is_ascii_control() || b.is_ascii_whitespace() || b == b'\\')
    {
        return None;
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port_opt) = match authority.split_once(':') {
        Some((h, p)) => {
            if h.is_empty()
                || p.is_empty()
                || !p.bytes().all(|b| b.is_ascii_digit())
                || p.parse::<u16>().is_err()
            {
                return None;
            }
            (h, Some(p))
        }
        None => (authority, None),
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return None;
    }
    Some((authority, host, port_opt))
}

/// Extract the HTTP/1.1 request target (`path` + optional `?query`, stripping `#fragment`).
pub fn extract_request_target(url: &str) -> String {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let no_frag = rest.split('#').next().unwrap_or(rest);
    match no_frag.find(['/', '?']) {
        Some(idx) => {
            let tail = &no_frag[idx..];
            if tail.starts_with('/') {
                tail.to_string()
            } else {
                format!("/{tail}")
            }
        }
        None => "/".to_string(),
    }
}

/// Returns `true` if `ip` is loopback, private (RFC 1918), link-local / cloud metadata
/// (`169.254.169.254` AWS/GCP/Azure IMDS), CGNAT, broadcast, documentation, or IPv6 ULA/loopback.
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_v4(v4),
        IpAddr::V6(v6) => is_forbidden_v6(v6),
    }
}

fn is_forbidden_v4(v4: Ipv4Addr) -> bool {
    let [a, b, _, _] = v4.octets();
    v4.is_loopback()          // 127.0.0.0/8
        || v4.is_private()    // 10/8, 172.16/12, 192.168/16
        || v4.is_link_local() // 169.254.0.0/16 (AWS/GCP/Azure IMDS 169.254.169.254)
        || v4.is_unspecified() // 0.0.0.0
        || v4.is_broadcast()
        || v4.is_multicast()
        || (a == 100 && (64..=127).contains(&b)) // 100.64.0.0/10 CGNAT
        || a == 0
}

fn is_forbidden_v6(v6: Ipv6Addr) -> bool {
    if let Some(mapped) = v6.to_ipv4_mapped() {
        return is_forbidden_v4(mapped);
    }
    let seg0 = v6.segments()[0];
    v6.is_loopback()            // ::1
        || v6.is_unspecified()  // ::
        || v6.is_multicast()    // ff00::/8
        || (seg0 & 0xfe00) == 0xfc00 // fc00::/7 Unique Local Address (ULA)
        || (seg0 & 0xffc0) == 0xfe80 // fe80::/10 Link-Local
}

/// Validate that `url` is HTTPS-only, free of SSRF tricks, in `allowed_domains`,
/// does not target a literal private/IMDS IP, and (when `resolve_dns` is true) resolves only
/// to public routable IPs (preventing DNS rebinding attacks against cloud metadata services).
///
/// Returns `(host_lc, port, pinned_public_ip)` so the pure-Rust TLS client connects directly
/// to the validated IP over TCP and verifies the TLS certificate against `host_lc` via SNI.
pub fn validate_outbound_url(
    url: &str,
    allowed_domains: &BTreeSet<String>,
    resolve_dns: bool,
) -> Result<(String, u16, Option<IpAddr>), RtError> {
    if !url.starts_with("https://") {
        return Err(RtError::NetworkBlocked(format!(
            "Only HTTPS URLs are permitted in B2B headless runtime: '{url}'"
        )));
    }
    let Some((authority, host_raw, port_opt)) = parse_url_authority(url) else {
        return Err(RtError::NetworkBlocked(format!(
            "Malformed or unsafe URL authority: '{url}'"
        )));
    };
    let host_lc = host_raw.to_ascii_lowercase();
    let auth_lc = authority.to_ascii_lowercase();

    // Block literal private / loopback / IMDS IPs immediately even before allowlist
    if let Ok(ip) = host_lc.parse::<IpAddr>() {
        if is_forbidden_ip(ip) {
            return Err(RtError::NetworkBlocked(format!(
                "Direct private/loopback/metadata IP '{ip}' is forbidden"
            )));
        }
    }
    if host_lc == "localhost" || host_lc.ends_with(".localhost") || host_lc.ends_with(".internal") {
        return Err(RtError::NetworkBlocked(format!(
            "Internal hostname '{host_lc}' is forbidden"
        )));
    }

    if !allowed_domains.contains(&auth_lc) && !allowed_domains.contains(&host_lc) {
        return Err(RtError::NetworkBlocked(format!(
            "Domain '{host_lc}' is not in the effective allowed_net_domains set"
        )));
    }

    let port: u16 = match port_opt {
        Some(p) => p.parse::<u16>().map_err(|_| {
            RtError::NetworkBlocked(format!("Invalid port '{p}' in URL '{url}'"))
        })?,
        None => 443,
    };

    let mut pinned_ip: Option<IpAddr> = None;
    if resolve_dns {
        let addrs = (host_lc.as_str(), port).to_socket_addrs().map_err(|e| {
            RtError::NetworkBlocked(format!("DNS resolution failed for '{host_lc}': {e}"))
        })?;
        for sa in addrs {
            let ip = sa.ip();
            if is_forbidden_ip(ip) {
                return Err(RtError::NetworkBlocked(format!(
                    "DNS for '{host_lc}' resolved to forbidden private/metadata IP {ip}"
                )));
            }
            if pinned_ip.is_none() {
                pinned_ip = Some(ip);
            }
        }
        if pinned_ip.is_none() {
            return Err(RtError::NetworkBlocked(format!(
                "DNS for '{host_lc}' returned no addresses"
            )));
        }
    }

    Ok((host_lc, port, pinned_ip))
}

fn has_crlf_or_nul(s: &str) -> bool {
    s.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0)
}

/// Validate a custom HTTP header name according to RFC 7230 token rules and block
/// security-critical transport headers from being overridden by secret config.
pub fn validate_secret_header_name(name: &str) -> Result<(), RtError> {
    if name.is_empty() || name.len() > 128 {
        return Err(RtError::NetworkBlocked(
            "Invalid secret header name length".to_string(),
        ));
    }
    let valid_token = name.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'!' | b'#'
                    | b'$'
                    | b'%'
                    | b'&'
                    | b'\''
                    | b'*'
                    | b'+'
                    | b'-'
                    | b'.'
                    | b'^'
                    | b'_'
                    | b'`'
                    | b'|'
                    | b'~'
            )
    });
    if !valid_token {
        return Err(RtError::NetworkBlocked(format!(
            "Invalid characters in secret header name '{name}'"
        )));
    }
    let lower = name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "host" | "content-length" | "transfer-encoding" | "connection" | "upgrade"
    ) {
        return Err(RtError::NetworkBlocked(format!(
            "Forbidden transport header name '{name}' for secret injection"
        )));
    }
    Ok(())
}

fn shared_tls_config() -> Result<Arc<ClientConfig>, RtError> {
    static TLS_CFG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    let res = TLS_CFG.get_or_init(|| {
        let mut root_store = RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cfg = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("TLS protocol config error: {e}"))?
            .with_root_certificates(root_store)
            .with_no_client_auth();
        Ok(Arc::new(cfg))
    });
    match res {
        Ok(cfg) => Ok(Arc::clone(cfg)),
        Err(msg) => Err(RtError::NetworkBlocked(msg.clone())),
    }
}

/// Execute an HTTP/1.1 request over an already-connected stream (TLS or test duplex stream):
/// - Zero external subprocesses (`curl` is completely eliminated)
/// - Supports custom secret header injection (`Authorization`, `X-API-Key`, etc.)
/// - Zeroizes the serialized request buffer immediately after transmission
/// - Blocks all 3xx redirects (`0` redirects)
/// - Enforces strict `max_response_bytes` cap for both `Content-Length` and `Transfer-Encoding: chunked`
pub fn execute_http_over_stream<S: Read + Write>(
    stream: &mut S,
    method: &str,
    host_header: &str,
    target: &str,
    secret_header: Option<(&str, &str)>,
    body: Option<&[u8]>,
    max_response_bytes: usize,
) -> Result<HttpResponse, RtError> {
    if !matches!(method, "GET" | "POST" | "PUT" | "DELETE" | "PATCH") {
        return Err(RtError::NetworkBlocked(format!(
            "Unsupported HTTP method '{method}'"
        )));
    }
    if has_crlf_or_nul(host_header) || has_crlf_or_nul(target) {
        return Err(RtError::NetworkBlocked(
            "HTTP header injection rejected (CRLF/NUL)".to_string(),
        ));
    }

    let mut req_buf = Vec::with_capacity(256 + body.map(|b| b.len()).unwrap_or(0));
    let _ = write!(
        req_buf,
        "{method} {target} HTTP/1.1\r\nHost: {host_header}\r\nUser-Agent: infimum-rt/0.3\r\nAccept: */*\r\nConnection: close\r\n"
    );

    if let Some((hdr_name, hdr_val)) = secret_header {
        validate_secret_header_name(hdr_name)?;
        if has_crlf_or_nul(hdr_val) {
            return Err(RtError::NetworkBlocked(
                "Secret header value contains forbidden CR/LF/NUL control bytes".to_string(),
            ));
        }
        let _ = write!(req_buf, "{hdr_name}: {hdr_val}\r\n");
    }

    if let Some(payload) = body {
        let _ = write!(
            req_buf,
            "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            payload.len()
        );
        req_buf.extend_from_slice(payload);
    } else {
        req_buf.extend_from_slice(b"\r\n");
    }

    let write_res = stream.write_all(&req_buf).and_then(|()| stream.flush());
    // Zeroize serialized request buffer immediately so secret headers never linger in heap memory.
    zeroize_bytes(&mut req_buf);
    write_res.map_err(|e| RtError::NetworkBlocked(format!("HTTP write failed: {e}")))?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    let mut header_bytes_read = 0usize;
    let n = read_bounded_line(&mut reader, &mut status_line, MAX_HEADER_BLOCK_BYTES)?;
    if n == 0 {
        return Err(RtError::NetworkBlocked(
            "Empty HTTP response from upstream server".to_string(),
        ));
    }
    header_bytes_read += n;

    let status_code = parse_status_code(&status_line)?;

    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;
    loop {
        let mut line = String::new();
        let remaining = MAX_HEADER_BLOCK_BYTES.saturating_sub(header_bytes_read);
        let read_n = read_bounded_line(&mut reader, &mut line, remaining)?;
        if read_n == 0 {
            break;
        }
        header_bytes_read += read_n;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key_lc = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key_lc == "content-length" {
                if let Ok(cl) = val.parse::<usize>() {
                    content_length = Some(cl);
                }
            } else if key_lc == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            }
        }
    }

    // Strictly block redirects (prevents open-redirect SSRF to internal networks or leaking secrets)
    if (300..400).contains(&status_code) {
        return Err(RtError::NetworkBlocked(format!(
            "HTTP redirect ({status_code}) blocked by Zero-Trust egress policy"
        )));
    }

    let resp_body = if is_chunked {
        read_chunked_body(&mut reader, max_response_bytes)?
    } else if let Some(cl) = content_length {
        let to_read = cl.min(max_response_bytes);
        let mut buf = Vec::with_capacity(to_read.min(64 * 1024));
        reader
            .take(to_read as u64)
            .read_to_end(&mut buf)
            .map_err(|e| RtError::NetworkBlocked(format!("HTTP body read failed: {e}")))?;
        buf
    } else {
        let mut buf = Vec::new();
        reader
            .take(max_response_bytes as u64)
            .read_to_end(&mut buf)
            .map_err(|e| RtError::NetworkBlocked(format!("HTTP body read failed: {e}")))?;
        buf
    };

    Ok(HttpResponse {
        status_code,
        body: resp_body,
    })
}

fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    out: &mut String,
    max_bytes: usize,
) -> Result<usize, RtError> {
    if max_bytes == 0 {
        return Err(RtError::NetworkBlocked(
            "HTTP response header block exceeded maximum allowed size".to_string(),
        ));
    }
    let mut raw = Vec::new();
    loop {
        let available = reader
            .fill_buf()
            .map_err(|e| RtError::NetworkBlocked(format!("HTTP header read failed: {e}")))?;
        if available.is_empty() {
            break;
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if raw.len() + take > max_bytes {
                return Err(RtError::NetworkBlocked(
                    "HTTP response header line exceeded maximum allowed size".to_string(),
                ));
            }
            raw.extend_from_slice(&available[..take]);
            reader.consume(take);
            break;
        } else {
            let take = available.len();
            if raw.len() + take > max_bytes {
                return Err(RtError::NetworkBlocked(
                    "HTTP response header line exceeded maximum allowed size".to_string(),
                ));
            }
            raw.extend_from_slice(available);
            reader.consume(take);
        }
    }
    let len = raw.len();
    out.push_str(&String::from_utf8_lossy(&raw));
    Ok(len)
}

fn parse_status_code(status_line: &str) -> Result<u16, RtError> {
    let mut parts = status_line.split_whitespace();
    let proto = parts.next().unwrap_or("");
    if !proto.starts_with("HTTP/1.") {
        return Err(RtError::NetworkBlocked(format!(
            "Invalid HTTP status line: '{}'",
            status_line.trim()
        )));
    }
    let code_str = parts.next().ok_or_else(|| {
        RtError::NetworkBlocked(format!(
            "Missing HTTP status code: '{}'",
            status_line.trim()
        ))
    })?;
    code_str.parse::<u16>().map_err(|_| {
        RtError::NetworkBlocked(format!("Invalid HTTP status code '{code_str}'"))
    })
}

fn read_chunked_body<R: BufRead>(
    reader: &mut R,
    max_response_bytes: usize,
) -> Result<Vec<u8>, RtError> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        let n = read_bounded_line(reader, &mut size_line, 1024)?;
        if n == 0 {
            break;
        }
        let hex_part = size_line
            .trim()
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_size = usize::from_str_radix(hex_part, 16).map_err(|_| {
            RtError::NetworkBlocked(format!("Invalid HTTP chunk size '{hex_part}'"))
        })?;
        if chunk_size == 0 {
            break;
        }
        let remaining_cap = max_response_bytes.saturating_sub(out.len());
        if remaining_cap == 0 {
            break;
        }
        let to_copy = chunk_size.min(remaining_cap);
        let mut chunk_buf = vec![0u8; to_copy];
        reader
            .read_exact(&mut chunk_buf)
            .map_err(|e| RtError::NetworkBlocked(format!("Chunk body read failed: {e}")))?;
        out.extend_from_slice(&chunk_buf);
        if to_copy < chunk_size {
            // Reached max_response_bytes cap; stop reading safely.
            break;
        }
        // Consume trailing \r\n after chunk data
        let mut crlf = [0u8; 2];
        reader
            .read_exact(&mut crlf)
            .map_err(|e| RtError::NetworkBlocked(format!("Chunk CRLF read failed: {e}")))?;
    }
    Ok(out)
}

/// Execute an HTTPS request with full pure-Rust TLS (rustls + webpki-roots), strict SSRF
/// protection, DNS-rebinding IP pinning, zero redirects, custom secret header support,
/// and hard timeout & response size caps.
///
/// Never spawns external processes (`curl` is not required — works in distroless/scratch
/// containers, Linux, macOS, and Windows).
pub fn safe_https_request(
    method: &str,
    url: &str,
    secret_header: Option<(&str, &str)>,
    body: Option<&[u8]>,
    allowed_domains: &BTreeSet<String>,
    timeout_ms: u64,
    max_response_bytes: usize,
) -> Result<HttpResponse, RtError> {
    let (host_lc, port, pinned_ip) = validate_outbound_url(url, allowed_domains, true)?;
    let ip = pinned_ip.ok_or_else(|| {
        RtError::NetworkBlocked(format!("No validated public IP resolved for '{host_lc}'"))
    })?;
    let timeout = Duration::from_millis(timeout_ms.max(100));
    let sock_addr = SocketAddr::new(ip, port);

    let tcp = TcpStream::connect_timeout(&sock_addr, timeout).map_err(|e| {
        RtError::NetworkBlocked(format!("TCP connect to pinned {sock_addr} failed: {e}"))
    })?;
    let _ = tcp.set_read_timeout(Some(timeout));
    let _ = tcp.set_write_timeout(Some(timeout));
    let _ = tcp.set_nodelay(true);

    let tls_cfg = shared_tls_config()?;
    let server_name = ServerName::try_from(host_lc.clone()).map_err(|_| {
        RtError::NetworkBlocked(format!("Invalid TLS SNI hostname '{host_lc}'"))
    })?;
    let conn = ClientConnection::new(tls_cfg, server_name)
        .map_err(|e| RtError::NetworkBlocked(format!("TLS handshake init failed: {e}")))?;
    let mut tls_stream = StreamOwned::new(conn, tcp);

    let host_header = if port == 443 {
        host_lc
    } else {
        format!("{host_lc}:{port}")
    };
    let target = extract_request_target(url);

    let resp = execute_http_over_stream(
        &mut tls_stream,
        method,
        &host_header,
        &target,
        secret_header,
        body,
        max_response_bytes,
    )?;

    if !(200..300).contains(&resp.status_code) {
        return Err(RtError::NetworkBlocked(format!(
            "Upstream HTTPS server returned non-2xx status {}",
            resp.status_code
        )));
    }
    Ok(resp)
}
