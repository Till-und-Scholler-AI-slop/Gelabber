//! When to ask again after the check at the app's start failed
//! (`web/src/auth/session.ts`).

use std::time::Duration;

use crate::ApiError;
use crate::gateway::jitter;

/// No server answers: about as often as an open web app looks for its
/// gateway, as a restart, or a network that comes up after the app, takes
/// seconds. Calmer after [`QUICK_TRIES`].
const AWAY: Duration = Duration::from_secs(2);
const QUICK_TRIES: u32 = 30;
const AWAY_LONG: Duration = Duration::from_secs(5);
/// A server answered, but not the question: it is there, and asking often
/// does not help it.
const ANSWERED: [Duration; 4] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

/// Failed checks in a row, counted apart by whether anyone answered.
#[derive(Clone, Copy, Debug, Default)]
pub struct SessionRetry {
    away: u32,
    answered: usize,
    quick: bool,
}

impl SessionRetry {
    /// How long to wait after `error`.
    pub fn after(&mut self, error: &ApiError) -> Duration {
        let wait = error
            .retry_after()
            .and_then(|s| Duration::try_from_secs_f64(s).ok());
        if wait.is_none() && nobody_there(error) {
            return self.away();
        }
        let step = ANSWERED[self.answered.min(ANSWERED.len() - 1)];
        self.answered += 1;
        self.quick = false;
        let step = step.mul_f64(0.8 + jitter() * 0.4);
        // Never before the server allows it.
        wait.map_or(step, |w| {
            step.max(w.saturating_add(w.min(AWAY_LONG).mul_f64(jitter() * 0.2)))
        })
    }

    /// How long to wait when nobody was there to answer.
    pub fn away(&mut self) -> Duration {
        self.quick = self.away < QUICK_TRIES;
        self.away = self.away.saturating_add(1);
        let step = if self.quick { AWAY } else { AWAY_LONG };
        step.mul_f64(0.8 + jitter() * 0.4)
    }

    /// The next try is a moment away: a page says that it is trying, not
    /// each start and end of a try.
    pub fn quick(&self) -> bool {
        self.quick
    }
}

/// No answer, or a proxy's that the server behind it gave none.
fn nobody_there(error: &ApiError) -> bool {
    match error {
        ApiError::Transport { .. } => true,
        _ => matches!(error.status(), Some(502..=504)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NetworkFault;

    fn secs(wait: Duration) -> f64 {
        wait.as_secs_f64()
    }

    #[test]
    fn a_server_that_is_away_is_looked_for_every_two_seconds_then_every_five() {
        let gone = ApiError::network(NetworkFault::Unreachable, "refused");
        let restarting = ApiError::api(502, "", "", serde_json::Value::Null);
        for error in [gone, restarting] {
            let mut retry = SessionRetry::default();
            for _ in 0..30 {
                let wait = secs(retry.after(&error));
                assert!((1.6..=2.4).contains(&wait), "{wait}");
                assert!(retry.quick());
            }
            for _ in 0..100 {
                let wait = secs(retry.after(&error));
                assert!((4.0..=6.0).contains(&wait), "{wait}");
                assert!(!retry.quick());
            }
        }
    }

    #[test]
    fn a_server_that_answers_is_asked_less_and_less_often() {
        for status in [401, 403, 429, 500] {
            let refused = ApiError::api(status, "", "", serde_json::Value::Null);
            let mut retry = SessionRetry::default();
            for step in [2.0, 5.0, 15.0, 30.0, 30.0] {
                let wait = secs(retry.after(&refused));
                assert!(
                    (step * 0.8..=step * 1.2).contains(&wait),
                    "{status}: {wait}"
                );
                assert!(!retry.quick());
            }
        }
    }

    #[test]
    fn the_server_says_how_long_to_wait() {
        let limited = |status, seconds| ApiError::Api {
            status,
            code: "rate_limited".into(),
            message: String::new(),
            fields: serde_json::Value::Null,
            retry_after: Some(seconds),
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        };
        for status in [429, 503] {
            let wait = secs(SessionRetry::default().after(&limited(status, 47.0)));
            assert!((47.0..=48.0).contains(&wait), "{status}: {wait}");
        }
        let wait = secs(SessionRetry::default().after(&limited(429, 0.0)));
        assert!(wait >= 1.6, "{wait}");
    }
}
