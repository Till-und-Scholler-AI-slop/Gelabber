//! The inbox's mentions (GEL-221): `GET /api/me/mentions`, page by page.

use crate::Client;
use crate::store::MentionRead;

impl Client {
    /// The newest page again, in place of what was read (the inbox
    /// opened); a page still on its way is dropped.
    pub fn load_mentions(&self) {
        self.read_mentions(MentionRead::First);
    }

    /// The next older page, unless a read is on its way or there is none.
    pub fn load_older_mentions(&self) {
        self.read_mentions(MentionRead::Older);
    }

    fn read_mentions(&self, read: MentionRead) {
        let epoch = self.epoch();
        let Some((round, before)) = self.write(|s| s.mentions.begin(read)) else {
            return;
        };
        let http = self.http().clone();
        let this = self.clone();
        self.spawn(async move {
            let page = http.mentions(before).await.ok();
            this.write_in(epoch, |s| s.mentions.answer(round, read, page));
        });
    }
}
