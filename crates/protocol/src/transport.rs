//! TLS transport using the platform root store (A10).

/// Build an HTTP client that trusts the system roots.
pub fn platform_client() -> Result<reqwest::Client, String> {
    let verifier = rustls_platform_verifier::Verifier::new(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
        .map_err(|error| error.to_string())?;
    let config = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(std::sync::Arc::new(verifier))
        .with_no_client_auth();
    reqwest::Client::builder()
        .use_preconfigured_tls(config)
        .build()
        .map_err(|error| error.to_string())
}
