//! Every request's id (GEL-216): 16 lowercase hex characters the API makes
//! itself. The response names it in `x-request-id`, the request's log lines
//! carry it as `request_id`, and a 5xx body repeats it (`error.rs`), so the
//! reference a person reads off an error finds its lines in the log.
//!
//! An `x-request-id` the caller sends is ignored: a caller could otherwise
//! put an id that collides with another request's into the log.

use axum::extract::Request;
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;

pub const HEADER: &str = "x-request-id";

/// The id, in the request's extensions for the layers inside this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestId(pub String);

tokio::task_local! {
    pub(crate) static CURRENT: String;
}

/// The outermost layer of `app()`: gives the request its id and runs the
/// rest of it with that id at hand ([`current`]).
pub async fn assign(mut request: Request, next: Next) -> Response {
    let id = new_id();
    request.extensions_mut().insert(RequestId(id.clone()));
    let mut response = CURRENT.scope(id.clone(), next.run(request)).await;
    response.headers_mut().insert(
        HEADER,
        HeaderValue::from_str(&id).expect("hex is a header value"),
    );
    response
}

/// The id of the request this task is answering; `None` outside a request
/// (a worker, a task the handler spawned).
pub fn current() -> Option<String> {
    CURRENT.try_with(Clone::clone).ok()
}

/// The random half of a v4 UUID: its last 16 hex characters fix only the
/// two variant bits.
fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[16..].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_16_lowercase_hex_characters() {
        let id = new_id();
        assert_eq!(id.len(), 16, "{id}");
        assert!(id.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
        assert_ne!(new_id(), id);
    }

    #[tokio::test]
    async fn current_is_the_scope_s_id_and_none_outside() {
        assert_eq!(current(), None);
        let inside = CURRENT.scope("0123456789abcdef".into(), async { current() });
        assert_eq!(inside.await.as_deref(), Some("0123456789abcdef"));
    }
}
