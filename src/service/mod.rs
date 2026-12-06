//! The HTTP service `shape serve`: the review page and the endpoints it calls, on this computer.
//! The plumbing and its protections are in [`http`], the endpoints in [`routes`], the page in
//! [`page`], the sync it runs in [`jobs`], the comparisons it computes in [`compare`]. There is
//! no sign-in yet, so the service listens only on a local address.

pub mod compare;
pub mod http;
pub mod jobs;
pub mod page;
pub mod routes;
pub mod store;

use anyhow::{anyhow, bail, Result};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Arc;

/// The addresses the service may listen on without sign-in.
pub const LOCAL_BINDS: [&str; 3] = ["127.0.0.1", "::1", "localhost"];

/// How the service is started.
#[derive(Debug, Clone)]
pub struct Options {
    /// The home folder holding shape.toml, the mirrors and the data.
    pub home: PathBuf,
    /// The address to listen on: one of [`LOCAL_BINDS`].
    pub bind: String,
    /// The port; 0 lets the system pick a free one.
    pub port: u16,
    /// The address browsers use; `None` is `http://localhost:<port>`.
    pub public_url: Option<String>,
    pub page: page::Page,
}

/// What every request handler shares: the settings the service was started with, and the sync.
#[derive(Debug)]
pub struct Context {
    pub home: PathBuf,
    /// The host names and page origins requests are accepted from.
    pub allowed: http::Allowed,
    pub page: page::Page,
    /// The running or last sync, and the lock of the settings.
    pub jobs: Arc<jobs::Jobs>,
    /// The comparisons computed on request.
    pub compare: Arc<compare::Comparisons>,
    /// How long a request waits for its comparison ([`compare::LIMIT`] unless changed).
    pub compare_limit: std::time::Duration,
}

impl Context {
    /// The context of a service listening on `port`, reached by browsers at `public_url`.
    pub fn new(
        home: PathBuf,
        port: u16,
        public_url: Option<&str>,
        page: page::Page,
    ) -> Result<Context> {
        Ok(Context {
            home,
            allowed: http::Allowed::new(port, public_url)?,
            page,
            jobs: Arc::new(jobs::Jobs::new()),
            compare: Arc::new(compare::Comparisons::new()),
            compare_limit: compare::LIMIT,
        })
    }
}

/// The address to listen on, if the service may listen there: without sign-in, only a local one.
pub fn local_address(bind: &str) -> Result<IpAddr> {
    if !LOCAL_BINDS.contains(&bind) {
        bail!(
            "refusing to listen on {bind}: sign-in is not available yet, so only 127.0.0.1, ::1 or localhost"
        );
    }
    if bind == "localhost" {
        return Ok(IpAddr::V4(Ipv4Addr::LOCALHOST));
    }
    bind.parse().map_err(|_| anyhow!("not an address: {bind}"))
}

/// Starts the service and answers requests until the program is stopped. Once listening it
/// prints the public address followed by `/`, with the real port when it was 0.
pub fn serve(options: Options) -> Result<()> {
    let ip = local_address(&options.bind)?;
    let server = tiny_http::Server::http(SocketAddr::new(ip, options.port))
        .map_err(|e| anyhow!("could not listen on {}:{}: {e}", options.bind, options.port))?;
    let port = server
        .server_addr()
        .to_ip()
        .map_or(options.port, |a| a.port());
    let ctx = Arc::new(Context::new(
        options.home,
        port,
        options.public_url.as_deref(),
        options.page,
    )?);
    println!("{}/", ctx.allowed.public_origin);
    for request in server.incoming_requests() {
        let ctx = Arc::clone(&ctx);
        std::thread::spawn(move || answer(&ctx, request));
    }
    Ok(())
}

/// Answers one request; a route that panics is answered 500 and the service carries on.
fn answer(ctx: &Context, mut request: tiny_http::Request) {
    let method = request.method().as_str().to_string();
    let url = request.url().to_string();
    let headers = request
        .headers()
        .iter()
        .map(|h| (h.field.as_str().to_string(), h.value.as_str().to_string()))
        .collect();
    let answer = reply(
        ctx,
        &method,
        &url,
        headers,
        request.as_reader(),
        routes::handle,
    );
    let _ = http::respond(request, answer);
}

/// The answer of `route` to a request, once accepted; 500 if `route` panics.
fn reply(
    ctx: &Context,
    method: &str,
    url: &str,
    headers: Vec<(String, String)>,
    body: &mut dyn std::io::Read,
    route: fn(&Context, &mut http::Incoming) -> http::Answer,
) -> http::Answer {
    match http::Incoming::accept(&ctx.allowed, method, url, headers, body) {
        Err(refused) => refused,
        Ok(mut incoming) => {
            std::panic::catch_unwind(AssertUnwindSafe(|| route(ctx, &mut incoming)))
                .unwrap_or_else(|_| http::Answer::error(500, "the service failed on this request"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_local_address_without_sign_in() {
        assert_eq!(local_address("127.0.0.1").unwrap(), Ipv4Addr::LOCALHOST);
        assert_eq!(local_address("localhost").unwrap(), Ipv4Addr::LOCALHOST);
        assert!(local_address("::1").unwrap().is_loopback());
        for public in ["0.0.0.0", "::", "192.168.1.2", "example.com", ""] {
            let refused = local_address(public).unwrap_err().to_string();
            assert!(refused.starts_with("refusing to listen on"), "{refused}");
            assert!(!refused.contains('\n'));
        }
    }

    #[test]
    fn a_route_that_panics_is_answered_500() {
        let ctx = Context::new(".".into(), 8777, None, page::Page::Built).unwrap();
        let ask = |route: fn(&Context, &mut http::Incoming) -> http::Answer| {
            let headers = vec![("host".to_string(), "localhost:8777".to_string())];
            reply(&ctx, "GET", "/", headers, &mut &b""[..], route).status
        };
        assert_eq!(ask(|_, _| panic!("a broken route")), 500);
        assert_eq!(ask(routes::handle), 200);
    }
}
