//! The plumbing of the service, under every route: which requests are accepted (addressed to the
//! service by name, from its own page), how a path is decoded and a JSON body read, and how an
//! answer is sent, always with the same protective headers.

use anyhow::{bail, Result};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::io::{Cursor, Read, Write};

/// The headers every answer carries besides its content type: nothing is kept in a cache (unless
/// the answer says otherwise, see [`Answer::with_cache`]), the content type is not guessed, and the
/// page cannot be shown inside another site's frame.
pub const SAFETY_HEADERS: [(&str, &str); 3] = [
    ("cache-control", "no-store"),
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
];

/// What the service answers to one request.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Cow<'static, [u8]>,
    /// A body that arrives over time, sent in place of `body` as it comes.
    pub stream: Option<Stream>,
    /// Headers of this answer only (such as `location` or `set-cookie`), after the others.
    pub extra: Vec<(&'static str, String)>,
    /// A `cache-control` rule in place of `no-store`, for a file a browser may keep.
    pub cache: Option<&'static str>,
}

/// A body read as it comes: each read that returns something is sent at once.
pub struct Stream(pub Box<dyn Read + Send>);

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Stream")
    }
}

impl Answer {
    /// An answer with this status, content type and body.
    pub fn new(
        status: u16,
        content_type: &'static str,
        body: impl Into<Cow<'static, [u8]>>,
    ) -> Answer {
        Answer {
            status,
            content_type,
            body: body.into(),
            stream: None,
            extra: Vec::new(),
            cache: None,
        }
    }

    /// The same answer with `rule` as its `cache-control` header in place of `no-store`.
    pub fn with_cache(mut self, rule: &'static str) -> Answer {
        self.cache = Some(rule);
        self
    }

    /// The same answer with one more header. A header may be given more than once.
    pub fn with_header(mut self, name: &'static str, value: String) -> Answer {
        self.extra.push((name, value));
        self
    }

    /// An answer whose body is read from `body` as it comes, until it ends.
    pub fn stream(
        status: u16,
        content_type: &'static str,
        body: impl Read + Send + 'static,
    ) -> Answer {
        Answer {
            stream: Some(Stream(Box::new(body))),
            ..Answer::new(status, content_type, Vec::new())
        }
    }

    /// A plain text answer.
    pub fn text(status: u16, text: &str) -> Answer {
        Answer::new(status, "text/plain", text.as_bytes().to_vec())
    }

    /// An HTML page.
    pub fn html(body: impl Into<Cow<'static, [u8]>>) -> Answer {
        Answer::new(200, "text/html; charset=utf-8", body)
    }

    /// A JSON answer.
    pub fn json(status: u16, value: &Value) -> Answer {
        Answer::new(status, "application/json", value.to_string().into_bytes())
    }

    /// A refusal or a failure in the shape every endpoint uses: `{"ok":false,"error":"..."}`.
    pub fn error(status: u16, message: &str) -> Answer {
        Answer::json(
            status,
            &serde_json::json!({ "ok": false, "error": message }),
        )
    }

    /// Every header the answer is sent with: its content type and the [`SAFETY_HEADERS`], the
    /// answer's own cache rule in place of the one there if it has one.
    pub fn headers(&self) -> Vec<(&'static str, &'static str)> {
        let mut headers = vec![("content-type", self.content_type)];
        headers.extend(
            SAFETY_HEADERS.map(|(name, value)| match (name, self.cache) {
                ("cache-control", Some(rule)) => (name, rule),
                _ => (name, value),
            }),
        );
        headers
    }
}

/// Sends `answer` to the client of `request`. A stream goes out in chunks, each as soon as it is
/// read; to an HTTP/1.0 client, which knows no chunks, all at once when it ends.
pub fn respond(request: tiny_http::Request, mut answer: Answer) -> std::io::Result<()> {
    let mut names: Vec<(&str, &str)> = answer.headers();
    names.extend(answer.extra.iter().map(|(n, v)| (*n, v.as_str())));
    let headers: Vec<tiny_http::Header> = names
        .iter()
        .filter_map(|(name, value)| tiny_http::Header::from_bytes(*name, *value).ok())
        .collect();
    if let Some(Stream(body)) = answer.stream.take() {
        if *request.http_version() >= (1, 1) {
            let mut writer = request.into_writer();
            return send_chunked(&mut writer, answer.status, &names, body);
        }
        let status = tiny_http::StatusCode(answer.status);
        return request.respond(tiny_http::Response::new(status, headers, body, None, None));
    }
    let length = answer.body.len();
    let response = tiny_http::Response::new(
        tiny_http::StatusCode(answer.status),
        headers,
        Cursor::new(answer.body),
        Some(length),
        None,
    )
    // The length is known: send it, rather than switching large bodies to chunks.
    .with_chunked_threshold(usize::MAX);
    request.respond(response)
}

/// Writes an HTTP/1.1 answer whose body is read from `body`: the status line, `headers`, then
/// each read as one chunk, flushed at once, and the last empty chunk when `body` ends. The
/// connection is closed afterwards. A client that goes away ends it with an error.
pub fn send_chunked(
    writer: &mut dyn Write,
    status: u16,
    headers: &[(&str, &str)],
    mut body: impl Read,
) -> std::io::Result<()> {
    let reason = tiny_http::StatusCode(status).default_reason_phrase();
    let mut head = format!("HTTP/1.1 {status} {reason}\r\n");
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("transfer-encoding: chunked\r\nconnection: close\r\n\r\n");
    writer.write_all(head.as_bytes())?;
    writer.flush()?;
    let mut buffer = vec![0u8; 16 << 10];
    loop {
        let read = body.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        writer.write_all(format!("{read:x}\r\n").as_bytes())?;
        writer.write_all(&buffer[..read])?;
        writer.write_all(b"\r\n")?;
        writer.flush()?;
    }
    writer.write_all(b"0\r\n\r\n")?;
    writer.flush()
}

/// Who may talk to the service: the host names a request may be addressed to, and the origins
/// of the pages that may call it. Both are the public address and the two local ones.
#[derive(Debug, Clone)]
pub struct Allowed {
    /// The origin browsers use, `scheme://host[:port]`.
    pub public_origin: String,
    pub hosts: Vec<String>,
    pub origins: Vec<String>,
}

impl Allowed {
    /// The hosts and origins of a service listening on `port`, reached by browsers at
    /// `public_url` (by default `http://localhost:<port>`).
    pub fn new(port: u16, public_url: Option<&str>) -> Result<Allowed> {
        let local = format!("http://localhost:{port}");
        let (public_origin, public_host) = origin_of(public_url.unwrap_or(&local))?;
        let mut origins = vec![public_origin.clone()];
        let mut hosts = vec![public_host];
        for host in [format!("localhost:{port}"), format!("127.0.0.1:{port}")] {
            let origin = format!("http://{host}");
            if !origins.contains(&origin) {
                origins.push(origin);
            }
            if !hosts.contains(&host) {
                hosts.push(host);
            }
        }
        Ok(Allowed {
            public_origin,
            hosts,
            origins,
        })
    }

    /// Whether a request with this `Host` header is addressed to the service. Refusing the
    /// others protects against DNS rebinding: a page on another site whose name is made to point
    /// to this computer.
    pub fn host_ok(&self, host: Option<&str>) -> bool {
        host.is_some_and(|h| self.hosts.iter().any(|allowed| allowed == h))
    }

    /// Whether `request` comes from the service's own page, or from no page at all (a program).
    /// With `required`, the request must name its origin.
    pub fn same_origin(&self, request: &Incoming, required: bool) -> bool {
        same_origin_rule(
            &self.origins,
            request.header("origin"),
            request.header("sec-fetch-site"),
            required,
        )
    }
}

/// The same-origin rule: a request from another web page carries its own `Origin` and
/// `Sec-Fetch-Site: cross-site`. When present, `Sec-Fetch-Site` must be `same-origin` or `none`
/// and `Origin` one of `origins`; without an `Origin`, the request passes unless it is
/// `required`. An empty header counts as absent.
pub fn same_origin_rule(
    origins: &[String],
    origin: Option<&str>,
    site: Option<&str>,
    required: bool,
) -> bool {
    if let Some(site) = site.filter(|s| !s.is_empty()) {
        if site != "same-origin" && site != "none" {
            return false;
        }
    }
    match origin.filter(|o| !o.is_empty()) {
        Some(origin) => origins.iter().any(|o| o == origin),
        None => !required,
    }
}

/// The origin (`scheme://host[:port]`, lower case, without a default port) and the host
/// (`host[:port]`) of an `http` or `https` address.
pub fn origin_of(url: &str) -> Result<(String, String)> {
    let Some((scheme, rest)) = url.split_once("://") else {
        bail!("not an http or https address: {url}");
    };
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => ":80",
        "https" => ":443",
        _ => bail!("not an http or https address: {url}"),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority
        .rsplit('@')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let host = authority
        .strip_suffix(default_port)
        .unwrap_or(&authority)
        .to_string();
    if host.is_empty() || host.starts_with(':') {
        bail!("no host in the address: {url}");
    }
    Ok((format!("{scheme}://{host}"), host))
}

/// One request, as the routes see it: the method, the decoded path, the query as it came, the
/// headers and the body still to be read.
pub struct Incoming<'a> {
    pub method: String,
    /// The path, percent-decoded.
    pub path: String,
    /// What follows `?` in the address, not decoded; empty without one.
    pub query: String,
    headers: Vec<(String, String)>,
    body: &'a mut dyn Read,
}

impl<'a> Incoming<'a> {
    /// Accepts a request addressed to the service (else 421) whose path decodes (else 400).
    pub fn accept(
        allowed: &Allowed,
        method: &str,
        url: &str,
        headers: Vec<(String, String)>,
        body: &'a mut dyn Read,
    ) -> Result<Incoming<'a>, Answer> {
        let host = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("host"))
            .map(|(_, value)| value.as_str());
        if !allowed.host_ok(host) {
            return Err(Answer::text(421, "wrong host"));
        }
        let (raw_path, query) = url.split_once('?').unwrap_or((url, ""));
        let Some(path) = decode_path(raw_path) else {
            return Err(Answer::text(400, "bad path"));
        };
        Ok(Incoming {
            method: method.to_string(),
            path,
            query: query.to_string(),
            headers,
            body,
        })
    }

    /// The value of the header `name` (any case), if the request has it.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The values of every header `name` (any case), in their order.
    pub fn headers_named(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    /// The body of a write: from the service's own page, `application/json`, at most `limit`
    /// bytes, and a JSON object. Anything else is answered with the reason.
    pub fn json_body(
        &mut self,
        allowed: &Allowed,
        limit: usize,
    ) -> Result<Map<String, Value>, Answer> {
        if !allowed.same_origin(self, false) {
            return Err(Answer::error(403, "refused: not from this page"));
        }
        if !is_json_type(self.header("content-type").unwrap_or("")) {
            return Err(Answer::error(
                415,
                "refused: the body must be application/json",
            ));
        }
        let mut bytes = Vec::new();
        let read = self.body.take(limit as u64 + 1).read_to_end(&mut bytes);
        if read.is_err() {
            return Err(Answer::error(400, "refused: the body could not be read"));
        }
        if bytes.len() > limit {
            return Err(Answer::error(413, "refused: body too large"));
        }
        match serde_json::from_slice::<Value>(&bytes) {
            Err(_) => Err(Answer::error(400, "refused: the body is not JSON")),
            Ok(Value::Object(object)) => Ok(object),
            Ok(_) => Err(Answer::error(
                400,
                "refused: the body must be a JSON object",
            )),
        }
    }
}

/// Whether a content type is `application/json`, with or without parameters (any case).
fn is_json_type(content_type: &str) -> bool {
    let lower = content_type.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("application/json") else {
        return false;
    };
    let rest = rest.trim_start();
    rest.is_empty() || rest.starts_with(';')
}

/// The percent-decoded path, or `None` when an escape is broken or the result is not UTF-8.
pub fn decode_path(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Whether a path segment is a plain name: letters, digits, `.`, `_` and `-`, not starting with
/// a dot (so no `..` and no hidden files), no slash or backslash.
pub fn plain_name(segment: &str) -> bool {
    let mut chars = segment.chars();
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    chars.next().is_some_and(plain) && chars.all(|c| plain(c) || c == '.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed() -> Allowed {
        Allowed::new(8777, Some("https://Review.Example.com/app")).unwrap()
    }

    fn incoming<'a>(headers: &[(&str, &str)], body: &'a mut &[u8]) -> Incoming<'a> {
        let mut all = vec![("Host".to_string(), "localhost:8777".to_string())];
        all.extend(headers.iter().map(|(n, v)| (n.to_string(), v.to_string())));
        Incoming::accept(&allowed(), "POST", "/api/x", all, body).unwrap()
    }

    #[test]
    fn hosts_and_origins_come_from_the_port_and_the_public_address() {
        let a = allowed();
        assert_eq!(a.public_origin, "https://review.example.com");
        assert_eq!(
            a.hosts,
            ["review.example.com", "localhost:8777", "127.0.0.1:8777"]
        );
        assert_eq!(
            a.origins,
            [
                "https://review.example.com",
                "http://localhost:8777",
                "http://127.0.0.1:8777"
            ]
        );
        let local = Allowed::new(9000, None).unwrap();
        assert_eq!(local.public_origin, "http://localhost:9000");
        assert_eq!(local.hosts, ["localhost:9000", "127.0.0.1:9000"]);
        assert!(Allowed::new(1, Some("ftp://x")).is_err());
        assert!(Allowed::new(1, Some("http:///path")).is_err());
    }

    #[test]
    fn origin_drops_the_default_port_and_any_user() {
        let o = |u| origin_of(u).unwrap();
        assert_eq!(o("http://a.b:80/x").0, "http://a.b");
        assert_eq!(o("https://a.b:443").1, "a.b");
        assert_eq!(o("https://a.b:8443?q").1, "a.b:8443");
        assert_eq!(o("http://me@[::1]:8777#f").0, "http://[::1]:8777");
    }

    #[test]
    fn only_requests_addressed_to_the_service_are_accepted() {
        let a = allowed();
        assert!(a.host_ok(Some("localhost:8777")));
        assert!(a.host_ok(Some("127.0.0.1:8777")));
        assert!(a.host_ok(Some("review.example.com")));
        assert!(!a.host_ok(Some("localhost:8778")));
        assert!(!a.host_ok(Some("evil.example:8777")));
        assert!(!a.host_ok(Some("LOCALHOST:8777")));
        assert!(!a.host_ok(Some("")));
        assert!(!a.host_ok(None));
        let mut body: &[u8] = b"";
        let wrong = Incoming::accept(
            &a,
            "GET",
            "/",
            vec![("host".into(), "evil.example".into())],
            &mut body,
        );
        let refused = wrong.err().unwrap();
        assert_eq!((refused.status, &*refused.body), (421, &b"wrong host"[..]));
    }

    #[test]
    fn the_same_origin_rule() {
        let origins = allowed().origins;
        let local = Some("http://localhost:8777");
        let other = Some("https://evil.example");
        // (origin, sec-fetch-site, origin required, accepted)
        let cases = [
            (None, None, false, true),
            (None, None, true, false),
            (Some(""), Some(""), false, true),
            (Some(""), None, true, false),
            (local, None, true, true),
            (local, Some("same-origin"), true, true),
            (local, Some("none"), false, true),
            (local, Some("same-site"), false, false),
            (local, Some("cross-site"), false, false),
            (None, Some("cross-site"), false, false),
            (None, Some("none"), false, true),
            (other, None, false, false),
            (other, Some("same-origin"), false, false),
            (Some("http://localhost:8778"), None, false, false),
            (Some("https://review.example.com"), None, true, true),
        ];
        for (origin, site, required, accepted) in cases {
            assert_eq!(
                same_origin_rule(&origins, origin, site, required),
                accepted,
                "origin {origin:?}, site {site:?}, required {required}"
            );
        }
    }

    #[test]
    fn plain_names() {
        for good in ["a", "repo", "my-repo_2", "x.json", "_a", "-a", "a..b"] {
            assert!(plain_name(good), "{good}");
        }
        for bad in ["", ".", "..", ".hidden", "a/b", "a\\b", "a b", "é", "a:b"] {
            assert!(!plain_name(bad), "{bad}");
        }
    }

    #[test]
    fn paths_are_percent_decoded() {
        assert_eq!(decode_path("/a%20b/%C3%A9").as_deref(), Some("/a b/é"));
        assert_eq!(decode_path("/a+b%2Fc").as_deref(), Some("/a+b/c"));
        assert_eq!(decode_path("/%"), None);
        assert_eq!(decode_path("/%2"), None);
        assert_eq!(decode_path("/%zz"), None);
        assert_eq!(decode_path("/%FF"), None);
        let mut body: &[u8] = b"";
        let headers = vec![("Host".into(), "localhost:8777".into())];
        let req = Incoming::accept(
            &allowed(),
            "GET",
            "/a%2Eb?x=%20",
            headers.clone(),
            &mut body,
        )
        .unwrap();
        assert_eq!((req.path.as_str(), req.query.as_str()), ("/a.b", "x=%20"));
        let bad = Incoming::accept(&allowed(), "GET", "/%E0", headers, &mut body);
        assert_eq!(bad.err().unwrap().status, 400);
    }

    #[test]
    fn json_bodies_and_their_refusals() {
        let json = ("Content-Type", "application/json");
        let read = |headers: &[(&str, &str)], body: &[u8], limit| {
            let mut body = body;
            let mut req = incoming(headers, &mut body);
            req.json_body(&allowed(), limit).map_err(|a| {
                let v: Value = serde_json::from_slice(&a.body).unwrap();
                (a.status, v["error"].as_str().unwrap().to_string())
            })
        };
        let object = read(&[json], br#"{"name":"a"}"#, 100).unwrap();
        assert_eq!(object["name"], "a");
        assert!(read(
            &[("content-type", "Application/JSON ; charset=utf-8")],
            b"{}",
            2
        )
        .is_ok());
        let refused =
            |headers: &[(&str, &str)], body: &[u8], limit| read(headers, body, limit).unwrap_err();
        let not_page = (403, "refused: not from this page".to_string());
        assert_eq!(
            refused(&[json, ("Origin", "https://evil.example")], b"{}", 9),
            not_page
        );
        assert_eq!(
            refused(&[json, ("Sec-Fetch-Site", "cross-site")], b"{}", 9),
            not_page
        );
        let wrong_type = (
            415,
            "refused: the body must be application/json".to_string(),
        );
        assert_eq!(refused(&[], b"{}", 9), wrong_type);
        assert_eq!(
            refused(&[("Content-Type", "text/plain")], b"{}", 9),
            wrong_type
        );
        assert_eq!(
            refused(&[("Content-Type", "application/jsonx")], b"{}", 9),
            wrong_type
        );
        assert_eq!(
            refused(&[json], br#"{"a":"long"}"#, 5),
            (413, "refused: body too large".to_string())
        );
        assert_eq!(
            refused(&[json], b"{nope", 99),
            (400, "refused: the body is not JSON".to_string())
        );
        for not_object in [&b"[1]"[..], b"null", b"\"a\"", b"3"] {
            assert_eq!(
                refused(&[json], not_object, 99),
                (400, "refused: the body must be a JSON object".to_string())
            );
        }
    }

    #[test]
    fn every_answer_carries_the_safety_headers() {
        let answer = Answer::error(404, "no such route");
        assert_eq!(&*answer.body, br#"{"error":"no such route","ok":false}"#);
        let headers = answer.headers();
        assert!(headers.contains(&("content-type", "application/json")));
        for header in SAFETY_HEADERS {
            assert!(headers.contains(&header));
        }
        // A file a browser may keep changes only its cache rule.
        let kept = Answer::new(200, "text/javascript", Vec::new()).with_cache("no-cache");
        let headers = kept.headers();
        assert_eq!(headers.len(), 1 + SAFETY_HEADERS.len());
        assert!(headers.contains(&("cache-control", "no-cache")));
        assert!(!headers.contains(&("cache-control", "no-store")));
        assert!(headers.contains(&("x-content-type-options", "nosniff")));
        assert!(headers.contains(&("x-frame-options", "DENY")));
    }

    #[test]
    fn a_stream_goes_out_in_chunks_with_the_same_headers() {
        let answer = Answer::stream(200, "application/x-ndjson", &b""[..]);
        assert!(answer.stream.is_some() && answer.body.is_empty());
        let mut out = Vec::new();
        let body = Read::chain(&b"{\"a\":1}\n"[..], &b"{\"b\":2}\n"[..]);
        send_chunked(&mut out, 200, &answer.headers(), body).unwrap();
        let text = String::from_utf8(out).unwrap();
        let (head, chunks) = text.split_once("\r\n\r\n").unwrap();
        let mut lines = head.split("\r\n");
        assert_eq!(lines.next(), Some("HTTP/1.1 200 OK"));
        let lines: Vec<&str> = lines.collect();
        for header in [
            "content-type: application/x-ndjson",
            "cache-control: no-store",
            "x-content-type-options: nosniff",
            "x-frame-options: DENY",
            "transfer-encoding: chunked",
            "connection: close",
        ] {
            assert!(lines.contains(&header), "{header}");
        }
        assert_eq!(chunks, "8\r\n{\"a\":1}\n\r\n8\r\n{\"b\":2}\n\r\n0\r\n\r\n");
    }
}
