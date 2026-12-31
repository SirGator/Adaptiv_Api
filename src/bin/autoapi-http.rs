//! Translate local AutoAPI frames to one fixed HTTP endpoint.
use autoapi::{Reply, Request, serve_frames};
use reqwest::{Url, blocking::Client, header::HeaderValue};
use std::{
    env,
    io::{self, Read},
    time::Duration,
};

const INSTANCE: &str = "x-autoapi-instance";

struct Endpoint {
    client: Client,
    url: Url,
    instance: Option<HeaderValue>,
    delivery: bool,
}

impl Endpoint {
    fn new(url: Url, delivery: bool) -> io::Result<Self> {
        let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]"));
        if !(url.scheme() == "https" || url.scheme() == "http" && local)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(io::Error::other(
                "expected HTTPS or loopback HTTP without credentials or fragment",
            ));
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(io::Error::other)?;
        Ok(Self {
            client,
            url,
            instance: None,
            delivery,
        })
    }

    fn exchange(&mut self, req: Request) -> io::Result<Reply> {
        if matches!(req, Request::Write { .. })
            || (!self.delivery
                && matches!(
                    req,
                    Request::Deliver { .. } | Request::Call { execute: true, .. }
                ))
        {
            return Ok(Reply::Error("delivery disabled".into()));
        }
        let mut post = self
            .client
            .post(self.url.clone())
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&req)?);
        if let Some(id) = &self.instance {
            post = post.header(INSTANCE, id);
        } else if !matches!(
            req,
            Request::Describe {} | Request::Commands {} | Request::DescribeStructured {}
        ) {
            return Ok(Reply::Error("describe first".into()));
        }
        let response = post.send().map_err(|e| io::Error::other(e.without_url()))?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(io::Error::other(format!("HTTP {}", response.status())));
        }
        let id = response
            .headers()
            .get(INSTANCE)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| io::Error::other("missing instance"))?;
        if self.instance.as_ref().is_some_and(|old| old != id) {
            return Err(io::Error::other("instance changed"));
        }
        self.instance = Some(id.clone());
        let mut bytes = vec![];
        response.take(1 << 20).read_to_end(&mut bytes)?;
        if bytes.len() >= 1 << 20 {
            return Err(io::Error::other("response too large"));
        }
        Ok(serde_json::from_slice(&bytes)?)
    }
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (url, delivery) = match args.as_slice() {
        [url] => (url, false),
        [flag, url] if flag == "--allow-delivery" => (url, true),
        _ => return Err(io::Error::other("autoapi-http [--allow-delivery] URL")),
    };
    let mut endpoint = Endpoint::new(Url::parse(url).map_err(io::Error::other)?, delivery)?;
    let mut failed = false;
    serve_frames(io::stdin().lock(), io::stdout().lock(), |req| {
        if failed {
            return Reply::Error("session closed".into());
        }
        endpoint.exchange(req).unwrap_or_else(|e| {
            failed = true;
            eprintln!("autoapi-http: {e}");
            Reply::Error("HTTP session failed".into())
        })
    })
}
