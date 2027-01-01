use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::Client;
use crate::http::ApiError;
use crate::models::{ClientFrame, ServerFrame};
use crate::store::{BoardChange, BoardWriteKind, Notice, Whiteboard};
use crate::whiteboard::BoardShape;

/// A change that is missing may still arrive this long.
const HOLE_WAIT: Duration = Duration::from_millis(300);
/// A failed read is tried again after this.
const READ_RETRY: Duration = Duration::from_secs(5);

/// The op key of clearing a whiteboard.
pub fn clear_whiteboard_op(server: Uuid) -> String {
    format!("whiteboard_clear:{server}")
}

impl Client {
    /// The whiteboard on screen, on every frame, or none (GEL-284): opens
    /// it at the gateway and closes any other.
    pub fn show_whiteboard(&self, server: Option<Uuid>) {
        let (close, open) = self.with_state(|s| {
            let close: Vec<Uuid> = s
                .open_whiteboards()
                .filter(|open| Some(*open) != server)
                .collect();
            let open = server.filter(|server| s.whiteboard(*server).is_none());
            (close, open)
        });
        for server in close {
            self.write(|s| s.close_whiteboard(server));
            self.send_frame(ClientFrame::Whiteboard {
                s: server,
                on: false,
            });
        }
        if let Some(server) = open {
            self.write(|s| s.open_whiteboard(server));
            self.send_frame(ClientFrame::Whiteboard {
                s: server,
                on: true,
            });
        }
    }

    /// A new socket, or one that lost the server's stream, has no board
    /// open.
    pub(super) fn reopen_whiteboards(&self) {
        let open: Vec<Uuid> = self.with_state(|s| s.open_whiteboards().collect());
        for s in open {
            self.send_frame(ClientFrame::Whiteboard { s, on: true });
        }
    }

    /// Opens the board again that could not be opened or read.
    pub fn retry_whiteboard(&self, server: Uuid) {
        self.with_whiteboard(server, |board| board.set_failed(false));
        self.send_frame(ClientFrame::Whiteboard {
            s: server,
            on: true,
        });
    }

    /// The own pointer is there on the open board.
    pub fn point_on_whiteboard(&self, server: Uuid, x: i32, y: i32) {
        self.send_frame(ClientFrame::WhiteboardCursor { s: server, x, y });
    }

    /// Puts a new element on the board, or one that was erased back in its
    /// old place `z`. It shows at once; a refusal takes the own change back,
    /// here as in [`Self::change_on_whiteboard`] and
    /// [`Self::take_off_whiteboard`].
    pub fn put_on_whiteboard(&self, server: Uuid, id: Uuid, shape: BoardShape, z: Option<i64>) {
        self.change_whiteboard(server, id, BoardChange::Put { shape, z });
    }

    /// Changes the account's own element.
    pub fn change_on_whiteboard(&self, server: Uuid, id: Uuid, shape: BoardShape) {
        self.change_whiteboard(server, id, BoardChange::Change(shape));
    }

    pub fn take_off_whiteboard(&self, server: Uuid, id: Uuid) {
        self.change_whiteboard(server, id, BoardChange::Remove);
    }

    /// "Leeren". Op key [`clear_whiteboard_op`].
    pub fn clear_whiteboard(&self, server: Uuid) {
        let http = self.http().clone();
        self.run(
            clear_whiteboard_op(server),
            async move { http.clear_whiteboard(server).await },
            |_, ()| {},
        );
    }

    pub(super) fn whiteboard_frame(&self, frame: ServerFrame) {
        let ServerFrame::Whiteboard {
            s,
            n,
            on,
            set,
            del,
            reset,
        } = frame
        else {
            return;
        };
        let read = self.with_whiteboard(s, |board| {
            board.heard_of(n);
            on || board.apply(n, set, del, reset)
        });
        if read == Some(true) {
            self.read_whiteboard(s);
        } else {
            self.watch_whiteboard_hole(s);
        }
    }

    pub(super) fn whiteboard_refused(&self, server: Uuid) {
        self.with_whiteboard(server, |board| board.set_failed(true));
    }

    fn with_whiteboard<R>(
        &self,
        server: Uuid,
        change: impl FnOnce(&mut Whiteboard) -> R,
    ) -> Option<R> {
        self.write(|s| s.whiteboards.get_mut(&server).map(change))
    }

    fn read_whiteboard(&self, server: Uuid) {
        let epoch = self.epoch();
        let Some(mut since) = self
            .with_whiteboard(server, Whiteboard::begin_read)
            .flatten()
        else {
            return;
        };
        let this = self.clone();
        self.spawn(async move {
            loop {
                let answer = this.http().whiteboard(server, since).await;
                let Ok(page) = answer else {
                    this.write_in(epoch, |s| {
                        s.whiteboards.get_mut(&server).map(Whiteboard::read_failed)
                    });
                    return this.later(READ_RETRY, move |client| {
                        let failed =
                            |s: &crate::State| s.whiteboard(server).is_some_and(Whiteboard::failed);
                        if client.with_state(failed) {
                            client.read_whiteboard(server);
                        }
                    });
                };
                let next =
                    this.write_in(epoch, |s| s.whiteboards.get_mut(&server)?.page(since, page));
                match next {
                    Some(Some(next)) => since = next,
                    Some(None) => return this.watch_whiteboard_hole(server),
                    None => return,
                }
            }
        });
    }

    fn watch_whiteboard_hole(&self, server: Uuid) {
        let Some(have) = self.with_whiteboard(server, Whiteboard::new_hole).flatten() else {
            return;
        };
        self.later(HOLE_WAIT, move |client| {
            let stayed = |s: &crate::State| {
                s.whiteboard(server)
                    .is_some_and(|board| board.hole_stayed(have))
            };
            if client.with_state(stayed) {
                client.read_whiteboard(server);
            }
        });
    }

    fn later(&self, wait: Duration, work: impl FnOnce(&Client) + Send + 'static) {
        let weak = self.weak();
        let timer = self.timer();
        self.runtime().spawn(async move {
            let _timer = timer;
            tokio::time::sleep(wait).await;
            if let Some(client) = Client::from_weak(&weak) {
                work(&client);
            }
        });
    }

    fn change_whiteboard(&self, server: Uuid, id: Uuid, change: BoardChange) {
        let start = self.write(|s| {
            let me = s.me()?.id;
            let board = s.whiteboards.get_mut(&server)?;
            Some(board.change(me, id, change))
        });
        if start == Some(true) {
            self.send_whiteboard_changes(server);
        }
    }

    fn send_whiteboard_changes(&self, server: Uuid) {
        let epoch = self.epoch();
        let this = self.clone();
        self.spawn(async move {
            let next = |s: &mut crate::State| {
                let next = s.whiteboards.get_mut(&server)?.next_write();
                s.drop_sent_whiteboards();
                next
            };
            while let Some(Some(write)) = this.write_in(epoch, next) {
                let (http, id) = (this.http(), write.id);
                let shape = |element: &crate::BoardElement| element.shape.clone();
                let answer: Result<_, ApiError> = match &write.kind {
                    BoardWriteKind::Remove => {
                        http.delete_board_element(server, id).await.map(|()| None)
                    }
                    BoardWriteKind::Put(element) => match shape(element) {
                        Some(shape) => http.put_board_element(server, id, &shape).await.map(Some),
                        None => Ok(None),
                    },
                    BoardWriteKind::Change(element) => match shape(element) {
                        Some(shape) => http
                            .change_board_element(server, id, &shape)
                            .await
                            .map(Some),
                        None => Ok(None),
                    },
                };
                let refused = answer.as_ref().err().cloned();
                let current = this.write_in(epoch, |s| {
                    if let Some(board) = s.whiteboards.get_mut(&server) {
                        board.written(&write, answer);
                    }
                });
                if let Some(error) = refused.filter(|_| current.is_some()) {
                    use gelabber_i18n::whiteboard;
                    this.notify(Notice::Failed {
                        failed: whiteboard::not_saved(),
                        gone: Some(whiteboard::element_gone()),
                        error,
                    });
                }
            }
        });
    }

    pub(super) fn drop_old_board_cursors(&self, now: Instant) {
        if self.with_state(|s| s.board_cursors_old(now)) {
            self.write(|s| s.drop_old_board_cursors(now));
        }
    }
}
