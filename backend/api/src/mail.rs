//! Outgoing account mail (#195): address confirmation, password reset, the
//! notice for a registration with a known address, the one for a sign-in
//! from a new device (GEL-254), beta invitations
//! (#517), the notice after an account was deleted and the one when a data
//! export is ready (#519), the warning before an unused account is deleted
//! (GEL-183), the mails around feedback (#542), the one that tells a
//! reporter an operator handled their report (GEL-136), and the mails
//! about an operator's block, delisting or disabling (GEL-176), whose
//! replies go to the operators, the one after an operator turned an
//! account's two-factor sign-in off (GEL-258), the three around a change
//! of the account's address (GEL-273), and the one after a passkey was
//! added (GEL-262).
//!
//! Mail goes to the operator's SMTP relay (`SMTP_*`), plain text, in the
//! account's language (`crate::i18n::mail` holds the texts). Sending runs in
//! the background after the response (`crate::auth`), so neither the relay's
//! speed nor its failures tell a caller whether an address has an account.
//! Failures are logged with the user id, never the address, and counted
//! per kind for `/metrics` (`gelabber_mail_failed_total`, GEL-40).

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lettre::Address;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::extension::ClientId;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::auth::device::{DeviceClient, DeviceOs};
use crate::config::{MailConfig, OperatorContact, SmtpSecurity};
use crate::feedback::Kind;
use crate::i18n::{self, Locale};

/// Per connection step; a hanging relay must not pile up tasks.
const SMTP_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone)]
pub struct Mailer {
    from: Mailbox,
    public_url: String,
    instance: String,
    transport: Transport,
    health: Arc<Health>,
    /// Mail tasks of this process still running ([`Self::spawn`]).
    running: Arc<tokio::sync::watch::Sender<usize>>,
}

#[derive(Clone)]
enum Transport {
    Smtp(AsyncSmtpTransport<Tokio1Executor>),
    /// Tests read what would have been sent.
    Memory(Arc<Mutex<Vec<Sent>>>),
    /// Tests: every mail fails, as with a relay that is down.
    Refusing,
}

/// What became of this process's mails: failures per [`Mail::kind`] (a
/// fixed set, so the metric's labels stay bounded) and whether the newest
/// mail failed, which Betrieb shows.
#[derive(Default)]
struct Health {
    failed: Mutex<BTreeMap<&'static str, u64>>,
    last_failed: AtomicBool,
}

/// One count in [`Mailer::running`], taken back when the task ends, also
/// by a panic.
struct Running(Arc<tokio::sync::watch::Sender<usize>>);

impl Running {
    fn start(running: Arc<tokio::sync::watch::Sender<usize>>) -> Self {
        running.send_modify(|count| *count += 1);
        Self(running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
    }
}

/// A mail as the memory transport keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub to: String,
    /// The `Reply-To` address, where the mail has one.
    pub reply_to: Option<String>,
    pub subject: String,
    pub body: String,
}

/// What a mail about an operator's measure says besides what happened
/// (GEL-176), and where replies go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasureNotice {
    pub reason: String,
    /// `None`: no end date.
    pub until: Option<chrono::DateTime<chrono::Utc>>,
    /// `None`: the mail names the instance's imprint.
    pub contact: Option<OperatorContact>,
    /// The `Reply-To` address, for a request to review the measure.
    pub reply_to: Option<String>,
}

/// What to tell the recipient. Tokens are the raw values from
/// [`crate::auth::tokens::issue`]; only their hashes are stored.
#[derive(Debug, Clone)]
pub enum Mail {
    ConfirmEmail {
        token: String,
    },
    ResetPassword {
        token: String,
    },
    /// Someone registered with an address that already has an account.
    AlreadyRegistered,
    /// An operator invited this address to register (#517); `link` is the
    /// invitation's registration link.
    BetaInvitation {
        link: String,
    },
    /// A provider account was connected to this account (#518), by the
    /// owner or by a sign-in that joined it; `provider_name` is "Google".
    ProviderConnected {
        provider_name: String,
    },
    /// A device the account did not use before signed in (GEL-254). It links
    /// to the settings page and carries no token.
    NewSignIn {
        client: DeviceClient,
        os: DeviceOs,
        at: chrono::DateTime<chrono::Utc>,
    },
    /// The account was deleted and its data is gone (#519); sent to the
    /// address it had, in the language it had. `kept_messages`: its
    /// messages in servers stayed for the others, without its name (GEL-291).
    AccountDeleted {
        kept_messages: bool,
    },
    /// Its owner deleted the account, which goes at `due` unless they sign
    /// in and restore it (GEL-291). Sent at once; it links to the sign-in
    /// page and carries no token.
    AccountDeletionScheduled {
        due: chrono::DateTime<chrono::Utc>,
    },
    /// The account's data export is ready to download until `expires_at`
    /// (#519). It links to the settings page and carries no token: the
    /// download needs the account's session.
    ExportReady {
        expires_at: chrono::DateTime<chrono::Utc>,
    },
    /// The account was not used for the retention period and is deleted on
    /// `delete_on` unless someone signs in (GEL-183). Sent 30 days and again
    /// 7 days before; it links to the sign-in page and carries no token.
    RetentionWarning {
        delete_on: chrono::NaiveDate,
    },
    /// A visitor sent the public feedback form with this address (#542);
    /// `link` confirms the entry. It never quotes the visitor's text.
    FeedbackConfirm {
        link: String,
    },
    /// To an operator: a new feedback entry, or with `reply` a new reply
    /// from its sender (#542). `sender` is `Name (address)` or a visitor's
    /// address, `excerpt` the start of the text, `link` the entry in
    /// Betrieb.
    FeedbackNotice {
        kind: Kind,
        reply: bool,
        sender: String,
        excerpt: String,
        link: String,
    },
    /// To the sender's account: the operators replied (#542). Without the
    /// reply; it links to the settings.
    FeedbackAnswered,
    /// To a visitor: an operator's reply `text` to the entry of `kind` they
    /// sent on `sent_on` (#542).
    FeedbackReply {
        kind: Kind,
        sent_on: chrono::DateTime<chrono::Utc>,
        text: String,
    },
    /// An operator handed the server to another member (GEL-179): with
    /// `to_you` to its new owner, otherwise to the former one. It links to
    /// the server.
    ServerTransferred {
        server_id: uuid::Uuid,
        server_name: String,
        to_you: bool,
    },
    /// To an operator: `count` reports were filed since the last such mail
    /// (GEL-172). `link` is the page "Meldungen" in Betrieb.
    ReportNotice {
        count: i64,
        link: String,
    },
    /// To a reporter: an operator closed their report about `name`, a
    /// server, the message from `name` or the person `name` (GEL-136).
    /// It never says how.
    ReportHandled {
        kind: crate::operator::reports::Kind,
        name: String,
    },
    /// To the owner: an operator blocked the server (GEL-176).
    ServerBlocked {
        server_name: String,
        notice: MeasureNotice,
    },
    /// To the owner: an operator took the server out of the directory.
    ServerDelisted {
        server_name: String,
        notice: MeasureNotice,
    },
    /// To the account: an operator disabled it.
    AccountDisabled {
        notice: MeasureNotice,
    },
    /// To the account: an operator turned its two-factor sign-in off
    /// (GEL-258). It links to the security settings.
    TwoFactorDisabled,
    /// To the address an account asked to move to (GEL-273): the link that
    /// moves it.
    ConfirmEmailChange {
        token: String,
    },
    /// To an address that already has an account, which someone asked to
    /// move another account to. Nothing changed.
    EmailInUse,
    /// To the address the account had: it now has `masked_new`
    /// ([`crate::auth::validate::masked_email`]). `contact` is whom to turn
    /// to if that was not its owner; `None`: the instance's imprint.
    EmailChanged {
        masked_new: String,
        contact: Option<OperatorContact>,
    },
    /// To the account: a passkey can now sign in to it (GEL-262). It does
    /// not name the passkey, which whoever added it chose.
    PasskeyAdded,
}

impl Mailer {
    pub fn new(config: &MailConfig) -> Result<Self, String> {
        let from: Mailbox = config
            .from
            .parse()
            .map_err(|err| format!("MAIL_FROM: {err}"))?;
        let builder = match config.security {
            SmtpSecurity::StartTls => {
                AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&config.host)
            }
            SmtpSecurity::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&config.host),
            SmtpSecurity::None => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
                &config.host,
            )),
        }
        .map_err(|err| format!("SMTP_HOST: {err}"))?;
        // EHLO with the instance's own name rather than the container's.
        let hello = config
            .public_url
            .host_str()
            .map(|host| ClientId::Domain(host.to_owned()))
            .unwrap_or_default();
        let mut builder = builder
            .port(config.port)
            .timeout(Some(SMTP_TIMEOUT))
            .hello_name(hello);
        if let Some((user, password)) = &config.credentials {
            builder = builder.credentials(Credentials::new(user.clone(), password.clone()));
        }
        Ok(Self::with_transport(
            from,
            &config.public_url,
            Transport::Smtp(builder.build()),
        ))
    }

    /// A mailer that keeps every mail in memory; see [`Self::outbox`].
    pub fn memory(public_url: &url::Url) -> Self {
        let from = "Gelabber <noreply@gelabber.test>"
            .parse()
            .expect("static mailbox");
        Self::with_transport(from, public_url, Transport::Memory(Arc::default()))
    }

    /// A mailer whose every mail fails; see [`Self::last_failed`].
    pub fn refusing(public_url: &url::Url) -> Self {
        let from = "Gelabber <noreply@gelabber.test>"
            .parse()
            .expect("static mailbox");
        Self::with_transport(from, public_url, Transport::Refusing)
    }

    fn with_transport(from: Mailbox, public_url: &url::Url, transport: Transport) -> Self {
        Self {
            from,
            public_url: public_url.as_str().trim_end_matches('/').to_owned(),
            instance: public_url.host_str().unwrap_or("Gelabber").to_owned(),
            transport,
            health: Arc::default(),
            running: Arc::new(tokio::sync::watch::Sender::new(0)),
        }
    }

    /// Runs `task`, which decides on and sends mail, after the response.
    /// It counts as running from this call until it ends, sent or not.
    pub fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) {
        let running = Running::start(self.running.clone());
        tokio::spawn(async move {
            let _running = running;
            task.await;
        });
    }

    /// Waits until every task spawned so far has ended, including those
    /// they spawned: a mail not sent by then is not sent at all. It covers
    /// only tasks already spawned: the deletion and export mails are spawned
    /// by their workers, so a test waits for the worker's pass first.
    pub async fn settled(&self) {
        let mut running = self.running.subscribe();
        // The sender lives in `self`, so the wait cannot end without zero.
        let _ = running.wait_for(|count| *count == 0).await;
    }

    /// The public URL links in mails start with, without a trailing slash.
    pub fn public_url(&self) -> &str {
        &self.public_url
    }

    /// Mails the memory transport took so far (empty for SMTP).
    pub fn outbox(&self) -> Vec<Sent> {
        match &self.transport {
            Transport::Memory(sent) => sent.lock().unwrap_or_else(|err| err.into_inner()).clone(),
            Transport::Smtp(_) | Transport::Refusing => Vec::new(),
        }
    }

    /// Whether the newest mail this process handed over failed; `false`
    /// before the first one.
    pub fn last_failed(&self) -> bool {
        self.health.last_failed.load(Ordering::Relaxed)
    }

    /// The failure counter in the Prometheus text format.
    pub fn render_metrics(&self, out: &mut String) {
        out.push_str("# HELP gelabber_mail_failed_total Mails the relay did not take, by kind.\n");
        out.push_str("# TYPE gelabber_mail_failed_total counter\n");
        let failed = self
            .health
            .failed
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        for (kind, count) in failed.iter() {
            out.push_str(&format!(
                "gelabber_mail_failed_total{{kind=\"{kind}\"}} {count}\n"
            ));
        }
    }

    pub async fn send(&self, to: &str, mail: &Mail, locale: Locale) -> Result<(), String> {
        let result = self.deliver(to, mail, locale).await;
        self.health
            .last_failed
            .store(result.is_err(), Ordering::Relaxed);
        if result.is_err() {
            *self
                .health
                .failed
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .entry(mail.kind())
                .or_insert(0) += 1;
        }
        result
    }

    async fn deliver(&self, to: &str, mail: &Mail, locale: Locale) -> Result<(), String> {
        let (subject, body) = self.render(mail, locale);
        let reply_to = mail.reply_to();
        match &self.transport {
            Transport::Memory(sent) => {
                sent.lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .push(Sent {
                        to: to.to_owned(),
                        reply_to: reply_to.map(str::to_owned),
                        subject,
                        body,
                    });
                Ok(())
            }
            Transport::Smtp(transport) => transport
                .send(self.message(to, reply_to, subject, body)?)
                .await
                .map(|_| ())
                .map_err(|err| format!("smtp: {err}")),
            Transport::Refusing => Err("refused".to_owned()),
        }
    }

    /// The plain-text message the relay gets.
    fn message(
        &self,
        to: &str,
        reply_to: Option<&str>,
        subject: String,
        body: String,
    ) -> Result<Message, String> {
        let mut message = Message::builder()
            .from(self.from.clone())
            .to(recipient(to)?);
        if let Some(reply_to) = reply_to {
            message = message.reply_to(recipient(reply_to)?);
        }
        message
            .subject(subject)
            .header(ContentType::TEXT_PLAIN)
            .body(body)
            .map_err(|err| format!("message: {err}"))
    }

    /// Subject and body in `locale` ([`i18n::mail::render`]).
    pub fn render(&self, mail: &Mail, locale: Locale) -> (String, String) {
        i18n::mail::render(locale, mail, &self.public_url, &self.instance)
    }
}

/// The stored address as a bare mailbox. Parsing it as `Name <addr>` would
/// deliver an older account's `a<victim@example.org>` to victim@example.org.
fn recipient(to: &str) -> Result<Mailbox, String> {
    let address: Address = to.parse().map_err(|err| format!("recipient: {err}"))?;
    Ok(Mailbox::new(None, address))
}

impl Mail {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::ConfirmEmail { .. } => "confirm_email",
            Self::ResetPassword { .. } => "reset_password",
            Self::AlreadyRegistered => "already_registered",
            Self::BetaInvitation { .. } => "beta_invitation",
            Self::ProviderConnected { .. } => "provider_connected",
            Self::NewSignIn { .. } => "new_sign_in",
            Self::AccountDeleted { .. } => "account_deleted",
            Self::AccountDeletionScheduled { .. } => "account_deletion_scheduled",
            Self::ExportReady { .. } => "export_ready",
            Self::RetentionWarning { .. } => "retention_warning",
            Self::FeedbackConfirm { .. } => "feedback_confirm",
            Self::FeedbackNotice { .. } => "feedback_notice",
            Self::FeedbackAnswered => "feedback_answered",
            Self::FeedbackReply { .. } => "feedback_reply",
            Self::ServerTransferred { .. } => "server_transferred",
            Self::ReportNotice { .. } => "report_notice",
            Self::ReportHandled { .. } => "report_handled",
            Self::ServerBlocked { .. } => "server_blocked",
            Self::ServerDelisted { .. } => "server_delisted",
            Self::AccountDisabled { .. } => "account_disabled",
            Self::TwoFactorDisabled => "two_factor_disabled",
            Self::ConfirmEmailChange { .. } => "confirm_email_change",
            Self::EmailInUse => "email_in_use",
            Self::EmailChanged { .. } => "email_changed",
            Self::PasskeyAdded => "passkey_added",
        }
    }

    /// Where replies go; `None`: to the sender.
    pub fn reply_to(&self) -> Option<&str> {
        match self {
            Self::ServerBlocked { notice, .. }
            | Self::ServerDelisted { notice, .. }
            | Self::AccountDisabled { notice } => notice.reply_to.as_deref(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mailer() -> Mailer {
        Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap())
    }

    #[tokio::test]
    async fn links_point_at_the_public_url_with_the_token_in_the_fragment() {
        let mailer = mailer();
        mailer
            .send(
                "ada@example.org",
                &Mail::ResetPassword {
                    token: "abc".into(),
                },
                Locale::De,
            )
            .await
            .unwrap();
        let sent = mailer.outbox();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, "ada@example.org");
        assert!(
            sent[0]
                .body
                .contains("https://chat.example.org/reset-password#token=abc"),
            "{}",
            sent[0].body
        );
        assert!(sent[0].body.contains("chat.example.org"));
    }

    #[test]
    fn feedback_mails_have_their_kinds() {
        let now = chrono::Utc::now();
        let mails = [
            Mail::FeedbackConfirm { link: "x".into() },
            Mail::FeedbackNotice {
                kind: Kind::Idea,
                reply: false,
                sender: "x".into(),
                excerpt: "x".into(),
                link: "x".into(),
            },
            Mail::FeedbackAnswered,
            Mail::FeedbackReply {
                kind: Kind::Idea,
                sent_on: now,
                text: "x".into(),
            },
        ];
        let kinds: Vec<&str> = mails.iter().map(Mail::kind).collect();
        assert_eq!(
            kinds,
            [
                "feedback_confirm",
                "feedback_notice",
                "feedback_answered",
                "feedback_reply"
            ]
        );
    }

    #[test]
    fn a_message_carries_its_reply_to() {
        let mailer = mailer();
        let header = |reply_to| {
            let message = mailer
                .message("ada@example.org", reply_to, "s".into(), "b".into())
                .unwrap();
            String::from_utf8(message.formatted()).unwrap()
        };
        assert!(
            header(Some("abuse@example.org")).contains("Reply-To: abuse@example.org\r\n"),
            "{}",
            header(Some("abuse@example.org"))
        );
        assert!(!header(None).contains("Reply-To"));
        assert!(
            mailer
                .message(
                    "ada@example.org",
                    Some("a<v@example.org>"),
                    "s".into(),
                    "b".into()
                )
                .is_err()
        );
    }

    #[test]
    fn recipients_are_bare_addresses() {
        let to = recipient("ada@example.org").unwrap();
        assert_eq!(to.name, None);
        assert_eq!(to.email.to_string(), "ada@example.org");
        for stored in ["a<victim@example.org>", "<victim@example.org>"] {
            assert!(recipient(stored).is_err(), "{stored}");
        }
    }

    #[test]
    fn smtp_transport_builds_for_every_security_mode() {
        for security in [
            SmtpSecurity::StartTls,
            SmtpSecurity::Tls,
            SmtpSecurity::None,
        ] {
            let config = MailConfig {
                host: "smtp.example.org".into(),
                port: security.default_port(),
                security,
                credentials: None,
                from: "Gelabber <noreply@example.org>".into(),
                public_url: url::Url::parse("https://chat.example.org").unwrap(),
            };
            assert!(Mailer::new(&config).is_ok(), "{security:?}");
        }
    }
}
