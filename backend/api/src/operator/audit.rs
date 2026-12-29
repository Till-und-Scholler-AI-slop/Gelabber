//! The operator audit trail (`operator_audit`). Every operator route except
//! the area bootstrap (`GET /api/operator`), the operator's own settings
//! (`PATCH /api/operator/preferences`), a feedback entry's image and
//! diagnostics (`GET /api/operator/feedback/{id}/image`, `…/diagnostics`) and
//! disabling an account that is disabled already writes exactly one row: a
//! mutation inside its own transaction, a read after it succeeded. There is
//! no read API; `deploy/README.md` documents the SQL.

use sqlx::PgConnection;
use tracing::info;
use uuid::Uuid;

use super::access::Operator;
use crate::error::ApiError;

/// What an operator did. Stored as text (`as_str`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    InvitationsList,
    InvitationsCreate,
    InvitationsRevoke,
    AccountsList,
    AccountsDisable,
    AccountsEnable,
    AccountsResend,
    AccountsConfirm,
    AccountsTwoFactorOff,
    AccountsDelete,
    AccountsMessage,
    AccountsMessages,
    ServersList,
    ServersDelist,
    ServersRelist,
    ServersBlock,
    ServersUnblock,
    ServersTransfer,
    ServersMembers,
    ReportsList,
    ReportsResolve,
    UsageRead,
    FeedbackList,
    FeedbackRead,
    FeedbackReply,
    FeedbackDone,
    FeedbackReopen,
    FeedbackDelete,
    NoticePublish,
    NoticeRemove,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvitationsList => "invitations.list",
            Self::InvitationsCreate => "invitations.create",
            Self::InvitationsRevoke => "invitations.revoke",
            Self::AccountsList => "accounts.list",
            Self::AccountsDisable => "accounts.disable",
            Self::AccountsEnable => "accounts.enable",
            Self::AccountsResend => "accounts.resend",
            Self::AccountsConfirm => "accounts.confirm",
            Self::AccountsTwoFactorOff => "accounts.totp_off",
            Self::AccountsDelete => "accounts.delete",
            Self::AccountsMessage => "accounts.message",
            Self::AccountsMessages => "accounts.messages",
            Self::ServersList => "servers.list",
            Self::ServersDelist => "servers.delist",
            Self::ServersRelist => "servers.relist",
            Self::ServersBlock => "servers.block",
            Self::ServersUnblock => "servers.unblock",
            Self::ServersTransfer => "servers.transfer",
            Self::ServersMembers => "servers.members",
            Self::ReportsList => "reports.list",
            Self::ReportsResolve => "reports.resolve",
            Self::UsageRead => "usage.read",
            Self::FeedbackList => "feedback.list",
            Self::FeedbackRead => "feedback.read",
            Self::FeedbackReply => "feedback.reply",
            Self::FeedbackDone => "feedback.done",
            Self::FeedbackReopen => "feedback.reopen",
            Self::FeedbackDelete => "feedback.delete",
            Self::NoticePublish => "notice.publish",
            Self::NoticeRemove => "notice.remove",
        }
    }
}

/// What a row names. No foreign keys: the row outlives its targets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Targets {
    pub user: Option<Uuid>,
    pub server: Option<Uuid>,
    pub report: Option<Uuid>,
    pub invitation: Option<Uuid>,
    pub feedback: Option<Uuid>,
}

/// Who wrote a row: an operator, or the API itself when a measure ended on
/// its own (`operator_id` NULL, `operator_email` [`SYSTEM`]).
#[derive(Debug, Clone, Copy)]
pub enum Actor<'a> {
    Operator(&'a Operator),
    System,
}

/// `operator_email` of the rows the API writes itself.
pub const SYSTEM: &str = "system";

/// Writes one audit row of `op` on `conn` and logs it.
pub async fn record(
    conn: &mut PgConnection,
    op: &Operator,
    action: Action,
    targets: Targets,
    detail: serde_json::Value,
) -> Result<(), ApiError> {
    record_by(conn, Actor::Operator(op), action, targets, detail).await
}

/// [`record`] for any [`Actor`].
pub async fn record_by(
    conn: &mut PgConnection,
    actor: Actor<'_>,
    action: Action,
    targets: Targets,
    detail: serde_json::Value,
) -> Result<(), ApiError> {
    let (operator_id, operator_email) = match actor {
        Actor::Operator(op) => (Some(op.user.id), op.user.email.as_str()),
        Actor::System => (None, SYSTEM),
    };
    sqlx::query(
        "INSERT INTO operator_audit (operator_id, operator_email, action, target_user, \
             target_server, target_report, target_invitation, detail, target_feedback) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(operator_id)
    .bind(operator_email)
    .bind(action.as_str())
    .bind(targets.user)
    .bind(targets.server)
    .bind(targets.report)
    .bind(targets.invitation)
    .bind(&detail)
    .bind(targets.feedback)
    .execute(&mut *conn)
    .await?;
    info!(
        operator_id = ?operator_id,
        action = action.as_str(),
        target_user = ?targets.user,
        target_server = ?targets.server,
        target_report = ?targets.report,
        target_invitation = ?targets.invitation,
        target_feedback = ?targets.feedback,
        "operator action"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_are_stored_as_area_dot_verb() {
        let all = [
            Action::InvitationsList,
            Action::InvitationsCreate,
            Action::InvitationsRevoke,
            Action::AccountsList,
            Action::AccountsDisable,
            Action::AccountsEnable,
            Action::AccountsResend,
            Action::AccountsConfirm,
            Action::AccountsTwoFactorOff,
            Action::AccountsDelete,
            Action::AccountsMessage,
            Action::AccountsMessages,
            Action::ServersList,
            Action::ServersDelist,
            Action::ServersRelist,
            Action::ServersBlock,
            Action::ServersUnblock,
            Action::ServersTransfer,
            Action::ServersMembers,
            Action::ReportsList,
            Action::ReportsResolve,
            Action::UsageRead,
            Action::FeedbackList,
            Action::FeedbackRead,
            Action::FeedbackReply,
            Action::FeedbackDone,
            Action::FeedbackReopen,
            Action::FeedbackDelete,
            Action::NoticePublish,
            Action::NoticeRemove,
        ];
        let names: std::collections::HashSet<_> = all.iter().map(|a| a.as_str()).collect();
        assert_eq!(names.len(), all.len());
        assert!(names.contains("servers.block"));
        assert!(names.contains("usage.read"));
        assert!(names.contains("feedback.delete"));
        assert!(names.contains("notice.publish"));
        assert!(names.iter().all(|name| name.split('.').count() == 2));
    }
}
