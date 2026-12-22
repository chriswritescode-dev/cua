// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Cua AI, Inc.

use std::time::Duration;

use crate::release_channel::ReleaseChannel;

pub(crate) const PACKAGE_URL: &str =
    "https://git.lab.cstech.dev/tooling/-/packages/generic/cua-driver";

const HTTP_TIMEOUT_SECONDS: u64 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HttpResponse {
    pub status: u16,
    pub final_url: String,
}

pub(crate) type TransportError = String;

pub(crate) trait HttpClient {
    fn get(&self, url: &str) -> Result<HttpResponse, TransportError>;
}

pub(crate) struct UreqClient {
    agent: ureq::Agent,
}

impl UreqClient {
    pub(crate) fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(HTTP_TIMEOUT_SECONDS)))
            .http_status_as_error(false)
            .build()
            .new_agent();
        Self { agent }
    }
}

impl HttpClient for UreqClient {
    fn get(&self, url: &str) -> Result<HttpResponse, TransportError> {
        use ureq::ResponseExt;
        let response = self
            .agent
            .get(url)
            .header(
                "User-Agent",
                concat!("cua-driver-rs/", env!("CARGO_PKG_VERSION")),
            )
            .call()
            .map_err(|error| error.to_string())?;
        Ok(HttpResponse {
            status: response.status().as_u16(),
            final_url: response.get_uri().to_string(),
        })
    }
}

pub(crate) fn resolve_latest(
    http: &dyn HttpClient,
    channel: ReleaseChannel,
) -> Result<String, String> {
    if channel != ReleaseChannel::Stable {
        return Err(
            "The nightly channel is unavailable because only stable builds are published."
                .to_owned(),
        );
    }
    let response = http.get(PACKAGE_URL).map_err(transport_error)?;
    if !(200..300).contains(&response.status) {
        return Err(format!(
            "{} returned HTTP {}",
            host_of(PACKAGE_URL),
            response.status
        ));
    }
    parse_version_from_url(&response.final_url)
}

fn transport_error(detail: TransportError) -> String {
    format!(
        "Could not reach {}: {detail}. Check your network, DNS, proxy or TLS settings and try again.",
        host_of(PACKAGE_URL)
    )
}

fn host_of(url: &str) -> &str {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split(['/', '?'])
        .next()
        .unwrap_or(url)
}

pub(crate) fn parse_version_from_url(final_url: &str) -> Result<String, String> {
    let Some(version) = final_url
        .strip_prefix(PACKAGE_URL)
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return Err(format!(
            "Package registry returned an unexpected URL: {final_url}"
        ));
    };
    if version.is_empty() || version.contains(['/', '?', '#']) {
        return Err(format!(
            "Package registry returned an unexpected package URL: {final_url}"
        ));
    }
    if crate::version_check::parse_package_version(version).is_none() {
        return Err(format!(
            "Package registry returned an invalid version in {final_url}"
        ));
    }
    Ok(version.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct MockHttp {
        response: Result<HttpResponse, TransportError>,
        calls: RefCell<Vec<String>>,
    }

    impl MockHttp {
        fn new(response: Result<HttpResponse, TransportError>) -> Self {
            Self {
                response,
                calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl HttpClient for MockHttp {
        fn get(&self, url: &str) -> Result<HttpResponse, TransportError> {
            self.calls.borrow_mut().push(url.to_owned());
            self.response.clone()
        }
    }

    fn ok(final_url: &str) -> Result<HttpResponse, TransportError> {
        Ok(HttpResponse {
            status: 200,
            final_url: final_url.to_owned(),
        })
    }

    fn version_url(version: &str) -> String {
        format!("{PACKAGE_URL}/{version}")
    }

    #[test]
    fn lookup_reads_the_version_from_the_redirect_target() {
        let http = MockHttp::new(ok(&version_url("0.84.1.2")));
        let latest = resolve_latest(&http, ReleaseChannel::Stable).unwrap();
        assert_eq!(latest, "0.84.1.2");
        assert_eq!(*http.calls.borrow(), vec![PACKAGE_URL.to_owned()]);
    }

    #[test]
    fn lookup_accepts_a_three_part_version() {
        let http = MockHttp::new(ok(&version_url("0.84.1")));
        assert_eq!(
            resolve_latest(&http, ReleaseChannel::Stable).unwrap(),
            "0.84.1"
        );
    }

    #[test]
    fn nightly_reports_that_only_stable_builds_are_published() {
        let http = MockHttp::new(ok(&version_url("0.84.1")));
        let error = resolve_latest(&http, ReleaseChannel::Nightly).unwrap_err();
        assert!(
            error.contains("only stable builds are published"),
            "{error}"
        );
        assert!(http.calls.borrow().is_empty());
    }

    #[test]
    fn lookup_rejects_http_errors() {
        let http = MockHttp::new(Ok(HttpResponse {
            status: 503,
            final_url: PACKAGE_URL.to_owned(),
        }));
        let error = resolve_latest(&http, ReleaseChannel::Stable).unwrap_err();
        assert_eq!(error, "git.lab.cstech.dev returned HTTP 503");
    }

    #[test]
    fn lookup_reports_transport_failures_with_the_host() {
        let http = MockHttp::new(Err("connection refused".to_owned()));
        let error = resolve_latest(&http, ReleaseChannel::Stable).unwrap_err();
        assert!(
            error.starts_with("Could not reach git.lab.cstech.dev:"),
            "{error}"
        );
        assert!(error.contains("connection refused"), "{error}");
    }

    #[test]
    fn url_parser_accepts_published_shapes() {
        assert_eq!(
            parse_version_from_url(&version_url("0.84.1")).unwrap(),
            "0.84.1"
        );
        assert_eq!(
            parse_version_from_url(&version_url("0.84.1.10")).unwrap(),
            "0.84.1.10"
        );
    }

    #[test]
    fn url_parser_rejects_other_hosts_schemes_and_paths() {
        for url in [
            "https://evil.example/tooling/-/packages/generic/cua-driver/0.84.1",
            "http://git.lab.cstech.dev/tooling/-/packages/generic/cua-driver/0.84.1",
            "https://git.lab.cstech.dev/tooling/-/packages/generic/other/0.84.1",
            "https://git.lab.cstech.dev/tooling/-/packages/generic/cua-driver/0.84.1/extra",
            "https://git.lab.cstech.dev/tooling/-/packages/generic/cua-driver/extra/0.84.1",
            PACKAGE_URL,
            &version_url("0.84.1?download=1"),
            &version_url("0.84.1#top"),
        ] {
            let error = parse_version_from_url(url).unwrap_err();
            assert!(error.contains("unexpected"), "{url}: {error}");
        }
    }

    #[test]
    fn url_parser_rejects_malformed_versions() {
        for version in [
            "",
            "latest",
            "v0.84.1",
            "0.84",
            "0.84.1.2.3",
            "0.84.1-beta",
            "0.84.1.2-beta",
            "0.84.1.x",
            "0.84..1",
            ".84.1",
            "0.84.1.",
        ] {
            let url = version_url(version);
            let error = parse_version_from_url(&url).unwrap_err();
            assert!(
                error.contains("unexpected") || error.contains("invalid version"),
                "{url}: {error}"
            );
        }
    }
}
