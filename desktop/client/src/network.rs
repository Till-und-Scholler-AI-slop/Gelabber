//! Why a request got no answer, in the few cases the interface words apart
//! (GEL-540): the sentence people read, and what the system said, for
//! "Details" and the log.

use gelabber_i18n::{auth, shell as texts};

/// A request that got no answer from the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkFault {
    /// No connection came about: refused, no such host, no route.
    Unreachable,
    /// No answer in time.
    TimedOut,
    /// The secure connection failed: a certificate or the TLS handshake.
    Tls,
    /// The connection broke off while the request or its answer was under
    /// way.
    Interrupted,
}

impl NetworkFault {
    /// The fault behind a failed reqwest request.
    pub fn of(error: &reqwest::Error) -> Self {
        // A TLS failure is a connect error too, so it goes first.
        if chain(error).any(is_tls) {
            Self::Tls
        } else if error.is_timeout() {
            Self::TimedOut
        } else if error.is_connect() {
            Self::Unreachable
        } else {
            Self::Interrupted
        }
    }

    /// The sentence people read, in the interface's language.
    pub fn text(self) -> &'static str {
        match self {
            Self::Unreachable => texts::network_unreachable(),
            Self::TimedOut => auth::error_timeout(),
            Self::Tls => texts::network_tls(),
            Self::Interrupted => texts::network_interrupted(),
        }
    }
}

/// What the system said about `error`, such as "Connection refused (os
/// error 111)": its innermost cause, else reqwest's own line, which names
/// the URL unless `error` went through `without_url`.
pub fn detail(error: &reqwest::Error) -> String {
    chain(error)
        .last()
        .map_or_else(|| error.to_string(), ToString::to_string)
}

/// The causes of `error`, outermost first.
fn chain(error: &reqwest::Error) -> impl Iterator<Item = &(dyn std::error::Error + 'static)> {
    std::iter::successors(std::error::Error::source(error), |cause| cause.source())
}

/// A rustls error, also inside the I/O errors that carry it: an I/O
/// error's `source` skips the error it wraps, so they are opened here.
fn is_tls(cause: &(dyn std::error::Error + 'static)) -> bool {
    let mut cause = cause;
    loop {
        if cause.is::<rustls::Error>() {
            return true;
        }
        match cause
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
        {
            Some(inner) => cause = inner,
            None => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    use super::*;

    /// A server at a fresh port that does `answer` with its first
    /// connection.
    fn serve(answer: impl FnOnce(std::net::TcpStream) + Send + 'static) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                answer(stream);
            }
        });
        port
    }

    /// A port nothing listens on.
    fn closed_port() -> u16 {
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn fail(url: &str, timeout: Option<Duration>) -> reqwest::Error {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut http = reqwest::Client::builder();
            if let Some(timeout) = timeout {
                http = http.timeout(timeout);
            }
            http.build().unwrap().get(url).send().await.unwrap_err()
        })
    }

    /// The sentence is plain; what the system said sits in the detail.
    #[test]
    fn a_refused_connection_is_a_server_that_cannot_be_reached() {
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let error = fail(&format!("http://127.0.0.1:{}/", closed_port()), None);
        let fault = NetworkFault::of(&error);
        assert_eq!(fault, NetworkFault::Unreachable);
        assert_eq!(
            fault.text(),
            "The server can’t be reached. Check the connection."
        );
        let detail = detail(&error);
        assert!(detail.to_lowercase().contains("refused"), "{detail}");
        assert!(!fault.text().contains(&detail));
    }

    #[test]
    fn no_answer_in_time_is_a_timeout() {
        let port = serve(|mut stream| {
            let mut buf = [0; 1024];
            let _ = stream.read(&mut buf);
            // Holds the connection without an answer until the client gives up.
            let _ = stream.read(&mut buf);
        });
        let error = fail(
            &format!("http://127.0.0.1:{port}/"),
            Some(Duration::from_millis(200)),
        );
        assert_eq!(NetworkFault::of(&error), NetworkFault::TimedOut);
    }

    /// Something at the port that does not speak TLS.
    #[test]
    fn a_failed_handshake_is_a_tls_fault() {
        let port = serve(|mut stream| {
            let mut buf = [0; 1024];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n");
        });
        let error = fail(&format!("https://127.0.0.1:{port}/"), None);
        assert_eq!(NetworkFault::of(&error), NetworkFault::Tls, "{error:?}");
    }

    #[test]
    fn a_connection_closed_before_the_answer_is_interrupted() {
        let port = serve(|mut stream| {
            let mut buf = [0; 1024];
            let _ = stream.read(&mut buf);
        });
        let error = fail(&format!("http://127.0.0.1:{port}/"), None);
        assert_eq!(
            NetworkFault::of(&error),
            NetworkFault::Interrupted,
            "{error:?}"
        );
    }

    /// A refused connection at a URL full of TLS words is still refused:
    /// only the causes count, never the URL.
    #[test]
    fn the_url_does_not_classify() {
        let url = format!("http://127.0.0.1:{}/ssl/tls/certificate", closed_port());
        let error = fail(&url, None);
        assert_eq!(NetworkFault::of(&error), NetworkFault::Unreachable);
    }
}
