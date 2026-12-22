//! How long a voice channel's call runs and its status line (GEL-162, web
//! voice/CallStatus.tsx, callDuration.ts): both in the call header, the
//! status under the channel's name in the sidebar too, and the dialog that
//! sets it.

use std::time::Duration;

use chrono::Utc;
use egui::{Color32, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::VOICE_STATUS_MAX;
use gelabber_i18n::{common as common_texts, voice as texts};
use uuid::Uuid;

use super::channel_sidebar::shell_icon_button;
use super::common::{self, paint_mid};
use super::state::{self, Dialog};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::{Button, Modal, TextField};

/// The pencil's button.
const PENCIL: f32 = 28.0;
const GAP: f32 = 10.0;

/// `formatCallDuration`: "0:07", "12:34", "1:02:10".
fn format_duration(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{rest:02}")
    } else {
        format!("{minutes}:{rest:02}")
    }
}

/// How long the channel's call runs, drawn again on the second; `None`
/// while it is empty or the server does not know.
pub fn duration(ctx: &egui::Context, app: &AppCtx, server: Uuid, channel: Uuid) -> Option<String> {
    let started = app
        .client
        .with_state(|s| s.call(server, channel)?.started_at)?;
    let running = Utc::now() - started;
    let into = running.num_milliseconds().rem_euclid(1000) as u64;
    ctx.request_repaint_after(Duration::from_millis(1000 - into));
    Some(format_duration(running.num_seconds()))
}

/// The width of `time` in its widest digits, so what follows it keeps its
/// place while it counts. The web uses `tabular-nums`; egui cannot turn on
/// font features.
fn steady_width(ui: &Ui, time: &str) -> f32 {
    ('0'..='9')
        .map(|digit| {
            let same = time.replace(|c: char| c.is_ascii_digit(), &digit.to_string());
            Block::single(ui, &same, text::UI, Color32::PLACEHOLDER).width()
        })
        .fold(0.0, f32::max)
}

/// The call header's duration and the pencil for the status.
pub struct HeaderLine {
    time: Option<Block>,
    /// The room `time` keeps ([`steady_width`]).
    time_width: f32,
    label: String,
    /// The status and that it can be set.
    status: Option<String>,
    may_set: bool,
}

impl HeaderLine {
    pub fn new(ui: &Ui, app: &AppCtx, server: Uuid, channel: Uuid) -> Self {
        let time = duration(ui.ctx(), app, server, channel);
        let (status, rights) = app.client.with_state(|s| {
            (
                s.call(server, channel).and_then(|c| c.status.clone()),
                s.status_rights(server, channel),
            )
        });
        let c = Theme::of(ui.ctx()).c;
        Self {
            label: time
                .as_deref()
                .map(texts::call_duration_label)
                .unwrap_or_default(),
            time_width: time.as_deref().map_or(0.0, |time| steady_width(ui, time)),
            time: time.map(|time| Block::single(ui, &time, text::UI, c.muted)),
            status,
            may_set: rights.set,
        }
    }

    /// The room it takes, a gap after each piece included.
    pub fn width(&self) -> f32 {
        let time = self.time.as_ref().map_or(0.0, |_| self.time_width + GAP);
        time + if self.may_set { PENCIL + GAP } else { 0.0 }
    }

    pub fn show(&self, ui: &mut Ui, server: Uuid, channel: Uuid, mut x: f32, mid: f32) {
        let id = Id::unique(("voice-call-line", channel));
        if let Some(time) = &self.time {
            paint_mid(ui.painter(), time, x, mid);
            let size = vec2(self.time_width, time.height());
            let rect = Rect::from_min_size(pos2(x, mid - size.y / 2.0), size);
            let said = ui.interact(rect, id.with("time"), Sense::hover());
            crate::widgets::announce(&said, egui::Role::Label, &self.label);
            x += self.time_width + GAP;
        }
        if self.may_set {
            let rect = Rect::from_min_size(pos2(x, mid - PENCIL / 2.0), Vec2::splat(PENCIL));
            let set = texts::call_status_set();
            let button = shell_icon_button(ui, rect, Icon::Pencil, 15.0, set, id.with("set"));
            if let Some(status) = &self.status {
                button.clone().on_hover_text(status);
            }
            if button.clicked() {
                open(ui.ctx(), server, channel, self.status.as_deref());
            }
        }
    }
}

/// The status under the channel's name in the sidebar, one line, the whole
/// of it on hover.
pub fn sidebar_row(ui: &Ui, slot: Rect, channel: Uuid, status: &str) {
    let c = Theme::of(ui.ctx()).c;
    let left = slot.left() + 36.0;
    let block = common::line(ui, status, text::META, c.muted, slot.right() - 8.0 - left);
    paint_mid(ui.painter(), &block, left, slot.center().y - 1.0);
    let response = ui.interact(slot, Id::unique(("voice-status", channel)), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, status);
    response.on_hover_text(status);
}

/// The status as it is typed.
pub struct Edit {
    pub server: Uuid,
    channel: Uuid,
    text: String,
}

/// Opens the dialog for the channel's status, now `status`.
pub fn open(ctx: &egui::Context, server: Uuid, channel: Uuid, status: Option<&str>) {
    let edit = Edit {
        server,
        channel,
        text: status.unwrap_or_default().to_owned(),
    };
    state::with(ctx, |s| s.dialog = Some(Dialog::CallStatus(edit)));
}

/// The dialog; false once it closes.
pub fn dialog(ui: &mut Ui, app: &AppCtx, edit: &mut Edit) -> bool {
    let ctx = ui.ctx().clone();
    let mut done = false;
    let output = Modal::new(
        ("call-status-dialog", edit.channel),
        texts::call_status_label(),
    )
    .show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 20.0;
            let field = TextField::new("call-status", &mut edit.text)
                .label(texts::call_status_label())
                .hint(Some(texts::call_status_hint()))
                .autofocus(true)
                .char_limit(VOICE_STATUS_MAX)
                .show(ui);
            let mut submit = field.submitted;
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 36.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    submit |= ui
                        .add(Button::new(common_texts::save()).primary())
                        .clicked();
                    done = ui
                        .add(Button::new(common_texts::cancel()).ghost())
                        .clicked();
                },
            );
            if submit {
                app.client
                    .set_voice_status(edit.server, edit.channel, &edit.text);
                done = true;
            }
        },
        None,
    );
    !(output.close_requested || done)
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use gelabber_call::{CallState, CallStatus};
    use serde_json::{Value, json};

    use super::*;
    use crate::app::testkit::{
        FakeApi, HOME, LENA, click, click_role, launcher, wait_for, wait_for_label, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;

    /// The voice channel "Wohnzimmer" of the stand-in's server.
    const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
    const SET: &str = "Kanalstatus festlegen";
    const CLEAR: &str = "Kanalstatus entfernen";

    #[test]
    fn durations_like_the_web() {
        let said = [0, 7, 754, 3730, 360_000, -1].map(format_duration);
        assert_eq!(
            said,
            ["0:00", "0:07", "12:34", "1:02:10", "100:00:00", "0:00"]
        );
    }

    /// The voice channel's page, in its call.
    fn in_call(api: &FakeApi) -> Harness<'static, Launcher> {
        let mut h = launcher(api, &format!("/s/{HOME}/c/{LOUNGE}"));
        wait_for(&mut h, "the channel and its subscription", |h| {
            h.query_by_label("Beitreten").is_some() && api.gateway.subscribed(HOME, None)
        });
        let call = h.state_mut().app().expect("the app").call().clone();
        call.set_state(CallState {
            status: CallStatus::Connected,
            server: Some(HOME.parse().unwrap()),
            channel: Some(LOUNGE.parse().unwrap()),
            ..CallState::default()
        });
        h
    }

    /// The gateway's snapshot: Lena sits in the channel; its `calls`
    /// beside.
    fn seated(api: &FakeApi, calls: Value) {
        api.gateway.push(json!({
            "op": "sig", "t": "r", "s": HOME, "calls": calls,
            "snap": [{"u": LENA, "c": LOUNGE, "v": false}]
        }));
    }

    fn sent(api: &FakeApi) -> Vec<Value> {
        let mut frames = api.gateway.sent_by_app();
        frames.retain(|f| f["op"] == "vst");
        frames
    }

    fn open_menu(h: &mut Harness<'_, Launcher>) {
        h.ctx.memory_mut(|m| {
            m.request_focus(Id::unique(("channel-row", LOUNGE.parse::<Uuid>().unwrap())))
        });
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
        wait_for_label(h, "Kanal öffnen");
    }

    /// GEL-725: the pencil after the duration keeps its place while the
    /// seconds count, whatever the digits' widths.
    #[test]
    fn the_pencil_stays_put_while_the_duration_counts() {
        let _config = TempConfig::new("call-duration-width");
        let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
        let mut h = in_call(&api);
        // Narrow digits, then wide ones.
        let pencils = [11, 44].map(|minutes| {
            let since = Utc::now().timestamp_millis() - (60 + minutes) * 60_000;
            seated(&api, json!([{"c": LOUNGE, "since": since}]));
            wait_for(&mut h, "the duration", |h| {
                h.query_by_label_contains(&format!("Anrufdauer 1:{minutes}:"))
                    .is_some()
            });
            h.get_by_role_and_label(Role::Button, SET).rect()
        });
        assert_eq!(pencils[0], pencils[1]);
    }

    /// GEL-162: the header counts from the start the server names and sets
    /// the status; everyone reads it under the channel's name, and the row's
    /// menu clears it.
    #[test]
    fn a_call_shows_its_duration_and_status() {
        let _config = TempConfig::new("call-status");
        let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
        let mut h = in_call(&api);
        let since = Utc::now().timestamp_millis() - 3_720_000;
        seated(&api, json!([{"c": LOUNGE, "since": since}]));
        wait_for(&mut h, "the duration", |h| {
            h.query_by_label_contains("Anrufdauer 1:02:").is_some()
        });

        click_role(&mut h, Role::Button, SET);
        wait_for(&mut h, "the dialog's field", |h| {
            h.query_by_role_and_label(Role::TextInput, "Kanalstatus")
                .is_some()
        });
        h.get_by_role_and_label(Role::TextInput, "Kanalstatus")
            .type_text(" Raid 🎮 ");
        h.run_steps(2);
        click_role(&mut h, Role::Button, "Speichern");
        let set = json!({"op": "vst", "s": HOME, "c": LOUNGE, "text": "Raid 🎮"});
        wait_for(&mut h, "the status sent", |_| sent(&api) == [set.clone()]);

        api.gateway.push(set);
        wait_for_label(&mut h, "Raid 🎮");
        open_menu(&mut h);
        click(&mut h, CLEAR);
        wait_for(&mut h, "the status cleared", |_| {
            sent(&api).last() == Some(&json!({"op": "vst", "s": HOME, "c": LOUNGE}))
        });
        // Refused: a notice, and the call goes on.
        api.gateway.push(json!({
            "op": "err", "e": "rate_limited", "r": "voice_status", "s": HOME, "c": LOUNGE
        }));
        wait_for_label(
            &mut h,
            "Der Kanalstatus wurde gerade zu oft geändert. Warte einen Moment.",
        );
        let call = h.state_mut().app().expect("the app").call().clone();
        assert_eq!(call.state().status, CallStatus::Connected);
    }
}
