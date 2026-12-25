pub(crate) fn client() -> reqwest::Client {
    #[cfg(target_os = "android")]
    {
        // The NativeActivity host ships no JVM certificate-verifier component.
        // Keep certificate and hostname validation using the bundled trust store.
        static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        CLIENT
            .get_or_init(|| {
                let roots = webpki_root_certs::TLS_SERVER_ROOT_CERTS
                    .iter()
                    .filter_map(|der| reqwest::Certificate::from_der(der.as_ref()).ok());
                reqwest::Client::builder()
                    .tls_certs_only(roots)
                    .build()
                    .expect("build the Android HTTPS client with bundled roots")
            })
            .clone()
    }
    #[cfg(all(test, not(any(target_os = "android", target_family = "wasm"))))]
    {
        static CLIENT: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
            reqwest::Client::builder()
                .no_proxy()
                .build()
                .expect("build test HTTP client")
        });
        CLIENT.clone()
    }
    #[cfg(not(any(test, target_os = "android", target_family = "wasm")))]
    {
        static CLIENT: std::sync::LazyLock<reqwest::Client> =
            std::sync::LazyLock::new(reqwest::Client::new);
        CLIENT.clone()
    }
    #[cfg(target_family = "wasm")]
    reqwest::Client::new()
}

pub(crate) fn get(url: impl reqwest::IntoUrl) -> reqwest::RequestBuilder {
    let request = client().get(url);
    #[cfg(not(target_family = "wasm"))]
    let request = request.header(
        reqwest::header::USER_AGENT,
        concat!("SpinoramaNative/", env!("CARGO_PKG_VERSION")),
    );
    request
}

#[cfg(target_family = "wasm")]
pub(crate) fn post_json(
    url: impl reqwest::IntoUrl,
    body: &serde_json::Value,
) -> reqwest::RequestBuilder {
    client().post(url).json(body)
}

pub(crate) async fn download(url: String, timeout_secs: u64) -> Result<Vec<u8>, String> {
    download_bytes(&url, timeout_secs)
        .await
        .map_err(|error| error.to_string())
}

pub(crate) async fn download_bytes(
    url: &str,
    timeout_secs: u64,
) -> Result<Vec<u8>, reqwest::Error> {
    send(url, timeout_secs)
        .await?
        .error_for_status()?
        .bytes()
        .await
        .map(|bytes| bytes.to_vec())
}

pub(crate) async fn response(url: String, timeout_secs: u64) -> Result<reqwest::Response, String> {
    send(&url, timeout_secs)
        .await
        .map_err(|error| error.to_string())
}

async fn send(url: &str, timeout_secs: u64) -> Result<reqwest::Response, reqwest::Error> {
    let request = get(url);
    #[cfg(not(target_family = "wasm"))]
    let request = request.timeout(std::time::Duration::from_secs(timeout_secs));
    #[cfg(target_family = "wasm")]
    let _ = timeout_secs;
    request.send().await
}
