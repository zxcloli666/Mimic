use http::HeaderMap;
use http::header::{ACCEPT, HeaderName, HeaderValue};
use mimic_core::{
    ClientHintsHeaders, FingerprintSpec, HeaderPolicy, HttpHeaderNormalizer, TargetBrowser,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderProfile {
    policy: HeaderPolicy,
    target_browser: TargetBrowser,
    sec_ch_ua_full_version_list: Option<String>,
}

impl HeaderProfile {
    pub fn from_fingerprint(spec: &FingerprintSpec) -> Self {
        let sec_ch_ua_full_version_list = build_full_version_list(spec);
        Self {
            policy: HeaderPolicy::from_fingerprint(spec),
            target_browser: spec.target_browser,
            sec_ch_ua_full_version_list,
        }
    }

    pub fn policy(&self) -> &HeaderPolicy {
        &self.policy
    }

    pub fn target_browser(&self) -> TargetBrowser {
        self.target_browser
    }

    pub fn user_agent(&self) -> &str {
        &self.policy.user_agent
    }

    pub fn accept(&self) -> &str {
        &self.policy.accept
    }

    pub fn accept_language(&self) -> &str {
        &self.policy.accept_language
    }

    pub fn client_hints(&self) -> Option<&ClientHintsHeaders> {
        self.policy.client_hints.as_ref()
    }

    pub fn sec_ch_ua_full_version_list(&self) -> Option<&str> {
        self.sec_ch_ua_full_version_list.as_deref()
    }

    pub fn apply_to_headers(&self, headers: &mut HeaderMap) {
        if should_replace_accept(headers)
            && let Ok(accept) = HeaderValue::from_str(&self.policy.accept)
        {
            headers.insert(ACCEPT, accept);
        }
        self.policy.normalize(headers);
        headers.remove(HeaderName::from_static("x-client-data"));
        if let Some(full_list) = &self.sec_ch_ua_full_version_list {
            let key = HeaderName::from_static("sec-ch-ua-full-version-list");
            if headers.contains_key(&key)
                && let Ok(val) = HeaderValue::from_str(full_list)
            {
                headers.insert(key, val);
            }
        }
    }
}

fn build_full_version_list(spec: &FingerprintSpec) -> Option<String> {
    let brand = match spec.target_browser {
        TargetBrowser::Chrome => "Google Chrome",
        TargetBrowser::Edge => "Microsoft Edge",
        TargetBrowser::Safari | TargetBrowser::Firefox => return None,
    };
    let ver = spec.browser_version.trim();
    let ver = if ver.is_empty() { "134.0.0.0" } else { ver };
    Some(format!(
        "\"Chromium\";v=\"{ver}\", \"Not:A-Brand\";v=\"24.0.0.0\", \"{brand}\";v=\"{ver}\""
    ))
}

impl HttpHeaderNormalizer for HeaderProfile {
    fn normalize(&self, headers: &mut HeaderMap) {
        self.apply_to_headers(headers);
    }
}

fn should_replace_accept(headers: &HeaderMap) -> bool {
    let Some(current) = headers.get(ACCEPT).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    if current.contains("text/html") {
        return true;
    }
    is_navigation_fetch(headers)
}

fn is_navigation_fetch(headers: &HeaderMap) -> bool {
    let dest_name = HeaderName::from_static("sec-fetch-dest");
    if headers
        .get(&dest_name)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("document"))
    {
        return true;
    }
    let mode_name = HeaderName::from_static("sec-fetch-mode");
    headers
        .get(&mode_name)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("navigate"))
}

#[cfg(test)]
mod tests {
    use super::HeaderProfile;
    use http::HeaderMap;
    use http::header::{ACCEPT, ACCEPT_LANGUAGE, HeaderName, HeaderValue, USER_AGENT};
    use mimic_core::{FingerprintSpec, HttpHeaderNormalizer, TargetBrowser, TargetOs};

    #[test]
    fn chrome_and_edge_set_coherent_headers_and_client_hints() {
        for (browser, expected_brand) in [
            (TargetBrowser::Chrome, "Google Chrome"),
            (TargetBrowser::Edge, "Microsoft Edge"),
        ] {
            let spec = FingerprintSpec::preset(browser, TargetOs::Windows, 7);
            let profile = HeaderProfile::from_fingerprint(&spec);
            let mut headers = HeaderMap::new();
            headers.insert(
                ACCEPT,
                HeaderValue::from_static("text/html,application/xml;q=0.9,*/*;q=0.8"),
            );
            profile.normalize(&mut headers);

            assert_eq!(headers[USER_AGENT].to_str().unwrap(), spec.user_agent);
            assert_eq!(
                headers[ACCEPT_LANGUAGE].to_str().unwrap(),
                spec.accept_language
            );
            assert!(headers[ACCEPT].to_str().unwrap().contains("image/avif"));
            assert!(
                headers["sec-ch-ua"]
                    .to_str()
                    .unwrap()
                    .contains(expected_brand)
            );
            assert_eq!(headers["sec-ch-ua-platform"].to_str().unwrap(), "\"Windows\"");
            assert_eq!(headers["sec-ch-ua-mobile"].to_str().unwrap(), "?0");
        }
    }

    #[test]
    fn safari_and_firefox_strip_client_hints_and_x_client_data() {
        for browser in [TargetBrowser::Safari, TargetBrowser::Firefox] {
            let spec = FingerprintSpec::preset(browser, TargetOs::MacOs, 11);
            let profile = HeaderProfile::from_fingerprint(&spec);
            let mut headers = HeaderMap::new();
            headers.insert(
                ACCEPT,
                HeaderValue::from_static(
                    "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8",
                ),
            );
            headers.insert(
                HeaderName::from_static("sec-ch-ua"),
                HeaderValue::from_static("\"Chromium\";v=\"134\""),
            );
            headers.insert(
                HeaderName::from_static("sec-ch-ua-platform"),
                HeaderValue::from_static("\"macOS\""),
            );
            headers.insert(
                HeaderName::from_static("sec-ch-ua-full-version-list"),
                HeaderValue::from_static("\"Chromium\";v=\"134.0.0.0\""),
            );
            headers.insert(
                HeaderName::from_static("x-client-data"),
                HeaderValue::from_static("CIu2yQE="),
            );

            profile.apply_to_headers(&mut headers);

            assert_eq!(headers[USER_AGENT].to_str().unwrap(), spec.user_agent);
            assert_eq!(
                headers[ACCEPT_LANGUAGE].to_str().unwrap(),
                spec.accept_language
            );
            assert_eq!(
                headers[ACCEPT].to_str().unwrap(),
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"
            );
            assert!(!headers.contains_key("sec-ch-ua"));
            assert!(!headers.contains_key("sec-ch-ua-platform"));
            assert!(!headers.contains_key("sec-ch-ua-full-version-list"));
            assert!(!headers.contains_key("x-client-data"));
        }
    }

    #[test]
    fn subresource_accept_header_is_preserved() {
        let spec = FingerprintSpec::preset(TargetBrowser::Safari, TargetOs::MacOs, 1);
        let profile = HeaderProfile::from_fingerprint(&spec);
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));

        profile.apply_to_headers(&mut headers);

        assert_eq!(headers[ACCEPT].to_str().unwrap(), "application/json");
    }
}
