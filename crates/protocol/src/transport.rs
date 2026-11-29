//! TLS transport using the platform root store (A10).

/// Build an HTTP client that trusts the system roots.
pub fn platform_client() -> Result<opencode_fetch::Client, String> {
    Ok(opencode_fetch::Client::new())
}
