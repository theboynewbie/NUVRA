use axum::{
    body::Body,
    extract::OriginalUri,
    http::{header, HeaderName, HeaderValue, Method, Request, Response, StatusCode},
    response::IntoResponse,
};
use std::sync::OnceLock;

static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn http_client() -> &'static reqwest::Client {
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("reqwest client")
    })
}

pub async fn proxy_phpmyadmin(
    OriginalUri(uri): OriginalUri,
    method: Method,
    req: Request<Body>,
) -> Response<Body> {
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/phpmyadmin/");
    let stripped = path_and_query
        .strip_prefix("/phpmyadmin")
        .unwrap_or(path_and_query);
    let upstream_path = if stripped.is_empty() { "/" } else { stripped };
    let target_url = format!("http://127.0.0.1:8449{}", upstream_path);

    let (parts, body) = req.into_parts();
    let body_bytes = match axum::body::to_bytes(body, 32 * 1024 * 1024).await {
        Ok(b) => b,
        Err(_) => {
            return (StatusCode::BAD_REQUEST, "Request body too large").into_response();
        }
    };

    let req_method = match reqwest::Method::from_bytes(method.as_str().as_bytes()) {
        Ok(m) => m,
        Err(_) => return (StatusCode::METHOD_NOT_ALLOWED, "Unsupported method").into_response(),
    };

    let mut builder = http_client().request(req_method, &target_url);
    for (name, value) in &parts.headers {
        if name == header::HOST || name == header::CONTENT_LENGTH {
            continue;
        }
        if let (Ok(rname), Ok(rval)) = (
            reqwest::header::HeaderName::from_bytes(name.as_str().as_bytes()),
            reqwest::header::HeaderValue::from_bytes(value.as_bytes()),
        ) {
            builder = builder.header(rname, rval);
        }
    }
    if !body_bytes.is_empty() {
        builder = builder.body(body_bytes);
    }

    let upstream = match builder.send().await {
        Ok(r) => r,
        Err(_) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                axum::response::Html(
                    "<h2>phpMyAdmin is not running on this server</h2><p>Ensure <code>nginx</code> and <code>php-fpm</code> are active and re-run <code>install.sh</code> on your Linux server.</p>",
                ),
            )
                .into_response();
        }
    };

    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut resp_builder = Response::builder().status(status);
    if let Some(headers_mut) = resp_builder.headers_mut() {
        for (name, value) in upstream.headers() {
            if name.as_str().eq_ignore_ascii_case("transfer-encoding") {
                continue;
            }
            if let Ok(hname) = HeaderName::from_bytes(name.as_str().as_bytes()) {
                if hname == header::LOCATION {
                    if let Ok(loc) = value.to_str() {
                        let rewritten = if loc.starts_with('/') && !loc.starts_with("/phpmyadmin") {
                            format!("/phpmyadmin{}", loc)
                        } else {
                            loc.to_string()
                        };
                        if let Ok(hv) = HeaderValue::from_str(&rewritten) {
                            headers_mut.append(hname, hv);
                            continue;
                        }
                    }
                }
                if let Ok(hval) = HeaderValue::from_bytes(value.as_bytes()) {
                    headers_mut.append(hname, hval);
                }
            }
        }
    }

    let resp_bytes = upstream.bytes().await.unwrap_or_default();
    resp_builder
        .body(Body::from(resp_bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
