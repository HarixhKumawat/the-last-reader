//! S3-compatible object storage: AWS S3, Cloudflare R2, Backblaze B2, MinIO and Wasabi.
//!
//! Requests are signed with SigV4. Listing uses `ListObjectsV2` with `/` as the delimiter,
//! so the browser walks one prefix at a time.

use std::collections::BTreeMap;

use hmac::{Hmac, Mac};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use roxmltree::{Document, Node};
use sha2::{Digest, Sha256};
use url::Url;

use super::{
    Entry, Folder, Listing, MAX_ENTRIES, Request, Response, S3Addressing, S3Config, Wire,
    ensure_ok, is_epub,
};
use crate::error::{Error, Result};
use crate::model::now_secs;

type HmacSha256 = Hmac<Sha256>;

const SERVICE: &str = "s3";
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const MAX_KEYS: usize = 1_000;
const AWS_HOST_SUFFIX: &str = "amazonaws.com";
const AWS_ENCODE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub fn root(config: &S3Config) -> Result<Folder> {
    if !config.is_configured() {
        return Err(Error::Http(
            "fill in the endpoint, region, bucket and keys first".into(),
        ));
    }

    Ok(Folder {
        id: normalize_prefix(&config.prefix),
        name: config.bucket.trim().to_string(),
    })
}

pub fn list<W: Wire>(wire: &W, config: &S3Config, folder: &str) -> Result<Listing> {
    let prefix = normalize_prefix(folder);
    let mut entries = Vec::new();
    let mut continuation: Option<String> = None;

    loop {
        let mut params = vec![
            ("list-type", "2".to_string()),
            ("delimiter", "/".to_string()),
            ("max-keys", MAX_KEYS.to_string()),
            ("prefix", prefix.clone()),
        ];
        if let Some(token) = &continuation {
            params.push(("continuation-token", token.clone()));
        }

        let target = target(config, "", Some(&query_string(&params)))?;
        let request = sign_get(&target, config, now_secs(), Vec::new())?;
        let response = wire.send(&request)?;
        let page = parse_page(&ensure_ok(response)?.body)?;
        entries.extend(page.entries);
        entries.truncate(MAX_ENTRIES);

        continuation = page.next;
        if !page.truncated || continuation.is_none() || entries.len() >= MAX_ENTRIES {
            break;
        }
    }

    Ok(Listing { entries })
}

pub fn download<W: Wire>(wire: &W, config: &S3Config, key: &str) -> Result<Response> {
    let target = target(config, key, None)?;
    wire.send(&sign_get(&target, config, now_secs(), Vec::new())?)
}

struct Target {
    url: Url,
    host: String,
}

fn target(config: &S3Config, key: &str, query: Option<&str>) -> Result<Target> {
    let endpoint = endpoint_url(config)?;
    let original_host = endpoint
        .host_str()
        .ok_or_else(|| Error::Http("the S3 endpoint has no host".into()))?
        .to_string();
    let virtual_hosted = match config.addressing {
        S3Addressing::VirtualHosted => true,
        S3Addressing::Path => false,
        S3Addressing::Auto => original_host.ends_with(AWS_HOST_SUFFIX),
    };

    let bucket = config.bucket.trim();
    let mut url = endpoint;
    if virtual_hosted {
        let host = format!("{bucket}.{original_host}");
        url.set_host(Some(&host))
            .map_err(|_| Error::Http("the bucket name does not fit the endpoint".into()))?;
    }

    let base = url.path().trim_matches('/').to_string();
    let bucket_path = (!virtual_hosted).then_some(bucket);
    set_key_path(&mut url, &base, bucket_path, key.trim_start_matches('/'))?;
    if let Some(query) = query {
        url.set_query(Some(query));
    }

    let host = match url.port() {
        Some(port) => format!("{}:{port}", url.host_str().unwrap_or_default()),
        None => url.host_str().unwrap_or_default().to_string(),
    };

    Ok(Target { url, host })
}

fn endpoint_url(config: &S3Config) -> Result<Url> {
    let raw = config.endpoint.trim();
    let raw = match raw.contains("://") {
        true => raw.to_string(),
        false => format!("https://{raw}"),
    };
    let mut url = Url::parse(&raw).map_err(|_| Error::Http("enter an S3 endpoint".into()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::Http(
            "enter an http:// or https:// S3 endpoint".into(),
        ));
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

fn set_key_path(url: &mut Url, base: &str, bucket: Option<&str>, key: &str) -> Result<()> {
    let mut segments = url
        .path_segments_mut()
        .map_err(|_| Error::Http("the S3 endpoint cannot hold a path".into()))?;
    segments.clear();
    for part in base.split('/').filter(|part| !part.is_empty()) {
        segments.push(part);
    }
    if let Some(bucket) = bucket {
        segments.push(bucket);
    }
    for part in key.split('/').filter(|part| !part.is_empty()) {
        segments.push(part);
    }
    if key.is_empty() || key.ends_with('/') {
        segments.push("");
    }
    Ok(())
}

fn normalize_prefix(raw: &str) -> String {
    let prefix = raw.trim().trim_start_matches('/');
    if prefix.is_empty() {
        return String::new();
    }
    match prefix.ends_with('/') {
        true => prefix.to_string(),
        false => format!("{prefix}/"),
    }
}

fn query_string(params: &[(&str, String)]) -> String {
    let mut pairs: Vec<(String, String)> = params
        .iter()
        .map(|(key, value)| (encode(key), encode(value)))
        .collect();
    pairs.sort();
    pairs
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn encode(value: &str) -> String {
    utf8_percent_encode(value, AWS_ENCODE).to_string()
}

fn sign_get(
    target: &Target,
    config: &S3Config,
    now: i64,
    extra: Vec<(&str, String)>,
) -> Result<Request> {
    let (date, stamp) = amz_date(now);
    let mut headers = BTreeMap::new();
    headers.insert("host".to_string(), target.host.clone());
    headers.insert("x-amz-content-sha256".to_string(), EMPTY_SHA256.to_string());
    headers.insert("x-amz-date".to_string(), stamp.clone());
    if !config.session_token.trim().is_empty() {
        headers.insert(
            "x-amz-security-token".to_string(),
            config.session_token.trim().to_string(),
        );
    }
    for (name, value) in extra {
        headers.insert(name.to_ascii_lowercase(), value);
    }

    let canonical_headers = headers
        .iter()
        .map(|(name, value)| format!("{name}:{}\n", value.trim()))
        .collect::<String>();
    let signed_headers = headers
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(";");
    let canonical_request = format!(
        "GET\n{}\n{}\n{canonical_headers}\n{signed_headers}\n{EMPTY_SHA256}",
        target.url.path(),
        target.url.query().unwrap_or_default(),
    );

    let scope = format!("{date}/{}/{SERVICE}/aws4_request", config.region.trim());
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );
    let key = signing_key(
        config.secret_key.trim(),
        &date,
        config.region.trim(),
        SERVICE,
    );
    let signature = hex(hmac_sha256(&key, string_to_sign.as_bytes()));
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        config.access_key.trim()
    );

    let mut request = Request::get(target.url.as_str());
    for (name, value) in &headers {
        request = request.header(name.clone(), value.clone());
    }
    Ok(request.header("Authorization", authorization))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(Sha256::digest(bytes).to_vec())
}

fn hmac_sha256(key: &[u8], bytes: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(bytes);
    mac.finalize().into_bytes().to_vec()
}

fn signing_key(secret: &str, date: &str, region: &str, service: &str) -> Vec<u8> {
    let date_key = hmac_sha256(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    let region_key = hmac_sha256(&date_key, region.as_bytes());
    let service_key = hmac_sha256(&region_key, service.as_bytes());
    hmac_sha256(&service_key, b"aws4_request")
}

fn hex(bytes: Vec<u8>) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `YYYYMMDD` and `YYYYMMDDTHHMMSSZ` for SigV4.
fn amz_date(now: i64) -> (String, String) {
    let days = now.div_euclid(86_400);
    let seconds = now.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds / 3_600;
    let minute = seconds % 3_600 / 60;
    let second = seconds % 60;

    (
        format!("{year:04}{month:02}{day:02}"),
        format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z"),
    )
}

/// Howard Hinnant's civil-from-days algorithm. No date crate needed.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = (z - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;

    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn parse_page(body: &[u8]) -> Result<Page> {
    let text = String::from_utf8_lossy(body);
    let document = Document::parse(&text)?;
    let root = document.root_element();
    if root.tag_name().name() != "ListBucketResult" {
        return Err(Error::Http(
            "the bucket returned an unexpected listing".into(),
        ));
    }

    let mut entries = Vec::new();
    for item in children(root, "Contents") {
        let Some(key) = child_text(item, "Key") else {
            continue;
        };
        if !is_epub(key) {
            continue;
        }
        let name = key.rsplit('/').next().unwrap_or(key).to_string();
        entries.push(Entry {
            id: key.to_string(),
            name,
            folder: false,
            size: child_text(item, "Size").and_then(|value| value.parse().ok()),
            modified: child_text(item, "LastModified").map(str::to_string),
            link: None,
        });
    }

    for item in children(root, "CommonPrefixes") {
        let Some(prefix) = child_text(item, "Prefix") else {
            continue;
        };
        let name = prefix
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(prefix)
            .to_string();
        entries.push(Entry {
            id: prefix.to_string(),
            name,
            folder: true,
            size: None,
            modified: None,
            link: None,
        });
    }

    Ok(Page {
        truncated: child_text(root, "IsTruncated") == Some("true"),
        next: child_text(root, "NextContinuationToken").map(str::to_string),
        entries,
    })
}

fn children<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Vec<Node<'a, 'input>> {
    node.children()
        .filter(|child| child.is_element() && child.tag_name().name() == name)
        .collect()
}

fn child_text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    children(node, name)
        .into_iter()
        .find_map(|child| child.text())
}

struct Page {
    entries: Vec<Entry>,
    truncated: bool,
    next: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> S3Config {
        S3Config {
            endpoint: "s3.amazonaws.com".into(),
            region: "us-east-1".into(),
            bucket: "examplebucket".into(),
            access_key: "AKIAIOSFODNN7EXAMPLE".into(),
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
            addressing: S3Addressing::VirtualHosted,
            ..S3Config::default()
        }
    }

    #[test]
    fn signs_the_aws_get_object_vector() {
        let target = target(&config(), "test.txt", None).unwrap();
        let request = sign_get(
            &target,
            &config(),
            1_369_353_600,
            vec![("range", "bytes=0-9".into())],
        )
        .unwrap();

        assert_eq!(
            request
                .headers
                .iter()
                .find(|(name, _)| name == "Authorization")
                .map(|(_, value)| value.as_str()),
            Some(
                "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
            )
        );
    }

    #[test]
    fn uses_virtual_hosted_urls_for_aws_and_path_style_for_compatible_hosts() {
        let aws = target(&config(), "Books/Book.epub", None).unwrap();
        assert_eq!(
            aws.url.as_str(),
            "https://examplebucket.s3.amazonaws.com/Books/Book.epub"
        );

        let r2 = S3Config {
            endpoint: "https://account.r2.cloudflarestorage.com".into(),
            bucket: "books".into(),
            addressing: S3Addressing::Auto,
            ..config()
        };
        let target = target(&r2, "Books/Book.epub", None).unwrap();
        assert_eq!(
            target.url.as_str(),
            "https://account.r2.cloudflarestorage.com/books/Books/Book.epub"
        );
    }

    #[test]
    fn parses_folders_files_and_pagination() {
        let body = br#"<?xml version="1.0"?>
            <ListBucketResult>
              <IsTruncated>true</IsTruncated>
              <NextContinuationToken>page-2</NextContinuationToken>
              <Contents><Key>Books/Book.epub</Key><Size>2048</Size><LastModified>2026-01-02T03:04:05Z</LastModified></Contents>
              <Contents><Key>Books/Notes.pdf</Key><Size>10</Size></Contents>
              <CommonPrefixes><Prefix>Books/Novels/</Prefix></CommonPrefixes>
            </ListBucketResult>"#;
        let page = parse_page(body).unwrap();

        assert_eq!(
            page.entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            ["Book.epub", "Novels"]
        );
        assert_eq!(page.entries[0].size, Some(2048));
        assert!(page.entries[1].folder);
        assert!(page.truncated);
        assert_eq!(page.next.as_deref(), Some("page-2"));
    }
}
