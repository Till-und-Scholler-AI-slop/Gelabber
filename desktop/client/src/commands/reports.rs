//! Reports that come back to the client (GEL-136): the open flags a flag
//! moderator sees counted, and the reporter's notices of handled reports.

use uuid::Uuid;

use crate::Client;
use crate::models::*;
use crate::store::{Notice, OpState};

impl Client {
    /// Whether the server has flags and report notices (v0.20). Serves
    /// v0.19 servers; remove in v0.21.
    fn takes_flags(&self) -> bool {
        self.http()
            .server_version()
            .is_some_and(|v| crate::version::at_least(&v, 0, 20))
    }

    /// Seeds a server's open-flag count from `GET /servers/{id}/flags`
    /// once, for a flag moderator; `fl` keeps it from there. Progress in
    /// `ops["flags:{server}"]`. A count a frame set first stays.
    pub fn load_flag_count(&self, server: Uuid) {
        let key = format!("flags:{server}");
        let asked = self.with_state(|s| s.flags.contains_key(&server) || s.op(&key).is_some());
        if asked || !self.takes_flags() {
            return;
        }
        self.write(|s| s.ops.insert(key.clone(), OpState::Pending));
        let http = self.http().clone();
        let epoch = self.epoch();
        let this = self.clone();
        self.spawn(async move {
            let result = http.flags(server).await;
            this.write_in(epoch, |s| match result {
                Ok(list) => {
                    s.flags.entry(server).or_default().pending = list.total;
                    s.ops.insert(key, OpState::Done);
                }
                Err(e) => {
                    s.ops.insert(key, OpState::Failed(e));
                }
            });
        });
    }

    /// The count the flag list just read says, without counting it as a
    /// change: the menu's badge follows the list on screen.
    pub fn note_flag_count(&self, server: Uuid, open: i64) {
        self.write(|s| s.flags.entry(server).or_default().pending = open);
    }

    /// Reads the open-flag counts already shown again: `fl` frames sent
    /// while the socket was down reached nobody here.
    pub(super) fn reload_flag_counts(&self) {
        let servers: Vec<Uuid> = self.with_state(|s| s.flags.keys().copied().collect());
        let epoch = self.epoch();
        for server in servers {
            let http = self.http().clone();
            let this = self.clone();
            self.spawn(async move {
                if let Ok(list) = http.flags(server).await {
                    this.write_in(epoch, |s| s.set_flags(server, list.total));
                }
            });
        }
    }

    /// `GET /api/report-notices` into `State::report_notices`: at the
    /// start and in every recovery. A failed read keeps what was there.
    pub(crate) fn load_report_notices(&self) {
        if !self.takes_flags() {
            return;
        }
        let http = self.http().clone();
        let epoch = self.epoch();
        let this = self.clone();
        self.spawn(async move {
            if let Ok(list) = http.report_notices().await {
                this.write_in(epoch, |s| s.report_notices = list);
            }
        });
    }

    /// `rh`: the notice joins the list and shows as a toast.
    pub(super) fn report_handled(&self, notice: ReportNotice) {
        let text = notice.text();
        if self.write(|s| s.add_report_notice(notice)) {
            self.notify(Notice::Info(text));
        }
    }

    /// "Ausblenden": the notice goes at once; when the server refuses for
    /// another reason than not knowing it (`404`), the list is read again.
    pub fn dismiss_report_notice(&self, id: Uuid) {
        self.write(|s| s.report_notices.retain(|n| n.id != id));
        let http = self.http().clone();
        let this = self.clone();
        self.spawn(async move {
            if let Err(e) = http.dismiss_report_notice(id).await
                && e.status() != Some(404)
            {
                this.load_report_notices();
            }
        });
    }
}
