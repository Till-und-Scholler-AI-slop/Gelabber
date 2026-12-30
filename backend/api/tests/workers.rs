//! A server starts every background worker (GEL-434). The other tests
//! switch workers off or run their passes by hand, so a worker that a server
//! never starts would pass all of them.

use crate::common;

use std::time::Duration;

use gelabber_api::push::webpush::Vapid;
use gelabber_api::{AppState, Config, Worker, Workers, app};
use sqlx::PgPool;

/// Configured as a server with push, link previews and the retention rule
/// on, the features whose workers need them.
fn server_state(pool: PgPool) -> AppState {
    let (vapid_private, _) = Vapid::generate();
    let config = Config::from_source(|key| match key {
        "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
        "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".to_owned()),
        "REDIS_URL" => Some(common::redis_url()),
        "VAPID_PRIVATE_KEY" => Some(vapid_private.clone()),
        "VAPID_SUBJECT" => Some("mailto:admin@test.example".to_owned()),
        "API_ACCOUNT_RETENTION_DAYS" => Some("365".to_owned()),
        _ => None,
    })
    .expect("server config");
    AppState::with_pool(&config, pool).expect("state")
}

/// Every worker of [`Workers::default`], as a server runs them, finishes a
/// pass. The intervals are shorter, so the test does not wait minutes for
/// the first sweep. The struct is taken apart field by field: a new worker
/// does not compile here until it is listed with the passes that show it ran.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_runs_every_background_worker(pool: PgPool) {
    let Workers {
        delivery,
        storage_cleanup,
        pictures,
        account_purge,
        account_export,
        account_retention,
        link_previews,
        presence_modes,
        last_call,
        feedback_sweep,
        audit_sweep,
        ban_deletions,
        report_mail,
        measure_expiry,
        scheduled_messages,
        polls,
        reminders,
        events,
        afk,
        calls,
        server_tags,
        join_requests,
        server_stats,
    } = Workers::default();
    let expected = [
        ("delivery", delivery, &[Worker::Delivery][..]),
        (
            "storage_cleanup",
            storage_cleanup,
            &[Worker::StorageDeletes, Worker::UploadExpiry],
        ),
        ("pictures", pictures, &[Worker::Pictures]),
        ("account_purge", account_purge, &[Worker::AccountPurge]),
        ("account_export", account_export, &[Worker::AccountExport]),
        (
            "account_retention",
            account_retention,
            &[Worker::AccountRetention],
        ),
        ("link_previews", link_previews, &[Worker::PreviewSweep]),
        ("presence_modes", presence_modes, &[Worker::PresenceModes]),
        ("last_call", last_call, &[Worker::LastCall]),
        ("feedback_sweep", feedback_sweep, &[Worker::FeedbackSweep]),
        ("audit_sweep", audit_sweep, &[Worker::AuditSweep]),
        ("ban_deletions", ban_deletions, &[Worker::BanDeletions]),
        ("report_mail", report_mail, &[Worker::ReportMail]),
        ("measure_expiry", measure_expiry, &[Worker::MeasureExpiry]),
        (
            "scheduled_messages",
            scheduled_messages,
            &[Worker::ScheduledMessages],
        ),
        ("polls", polls, &[Worker::Polls]),
        ("reminders", reminders, &[Worker::Reminders]),
        ("events", events, &[Worker::Events]),
        ("afk", afk, &[Worker::Afk]),
        ("calls", calls, &[Worker::Calls]),
        ("server_tags", server_tags, &[Worker::ServerTags]),
        ("join_requests", join_requests, &[Worker::JoinRequests]),
        ("server_stats", server_stats, &[Worker::ServerStats]),
    ];
    for (name, every, passes) in &expected {
        assert!(every.is_some(), "Workers::default() leaves {name} off");
        assert!(!passes.is_empty(), "{name} lists no passes");
    }

    let mut state = server_state(pool);
    let short = |every: Option<Duration>| every.map(|_| Duration::from_millis(50));
    state.workers = Workers {
        delivery: short(delivery),
        storage_cleanup: short(storage_cleanup),
        pictures: short(pictures),
        account_purge: short(account_purge),
        account_export: short(account_export),
        account_retention: short(account_retention),
        link_previews: short(link_previews),
        presence_modes: short(presence_modes),
        last_call: short(last_call),
        feedback_sweep: short(feedback_sweep),
        audit_sweep: short(audit_sweep),
        ban_deletions: short(ban_deletions),
        report_mail: short(report_mail),
        measure_expiry: short(measure_expiry),
        scheduled_messages: short(scheduled_messages),
        polls: short(polls),
        reminders: short(reminders),
        events: short(events),
        afk: short(afk),
        calls: short(calls),
        server_tags: short(server_tags),
        join_requests: short(join_requests),
        server_stats: short(server_stats),
    };
    let _app = app(state.clone());

    for (name, _, passes) in expected {
        for &worker in passes {
            tokio::time::timeout(Duration::from_secs(30), state.worker_passes.first(worker))
                .await
                .unwrap_or_else(|_| panic!("{name}: no pass of {worker:?}"));
        }
    }
}
