//! A reload must fetch the current page, including after a deployment where
//! timestamps are unchanged. Give the entire module graph one content-based
//! path so relative imports and wasm-bindgen's WASM URL follow the same build.
use axum::{
    Router,
    body::Bytes,
    extract::Request,
    http::{HeaderValue, Uri, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect},
    routing::get,
};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::Path,
};
use tower_http::services::ServeDir;

fn fingerprint(dir: &Path) -> io::Result<u64> {
    let mut hash = DefaultHasher::new();
    let mut entries = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let kind = entry.file_type()?;
        entry.file_name().hash(&mut hash);
        if kind.is_dir() {
            fingerprint(&entry.path())?.hash(&mut hash);
        } else if kind.is_file() {
            fs::read(entry.path())?.hash(&mut hash);
        }
    }
    Ok(hash.finish())
}

pub fn site(root: &Path) -> io::Result<Router> {
    let prefix = format!("/assets/{:016x}", fingerprint(root)?);
    let page = Bytes::from(fs::read_to_string(root.join("index.html"))?.replacen(
        "<head>",
        &format!("<head>\n  <base href=\"{prefix}/\">"),
        1,
    ));
    let index = get(move |uri: Uri| async move {
        if uri.path() == "/" && uri.query().is_none() {
            return Redirect::temporary("/?multiplayer").into_response();
        }
        Html(page).into_response()
    });

    let versioned = format!("{prefix}/");
    let cache_policy = middleware::from_fn(move |request: Request, next: Next| {
        let asset = request.uri().path().starts_with(&versioned);
        async move {
            let mut response = next.run(request).await;
            let policy = if asset && response.status().is_success() {
                "public, max-age=31536000, immutable"
            } else {
                "no-store"
            };
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static(policy));
            response
        }
    });
    let files = ServeDir::new(root).append_index_html_on_directories(false);
    Ok(Router::new()
        .route("/", index.clone())
        .route("/index.html", index)
        .nest_service(&prefix, files.clone())
        .fallback_service(files)
        .layer(cache_policy))
}
