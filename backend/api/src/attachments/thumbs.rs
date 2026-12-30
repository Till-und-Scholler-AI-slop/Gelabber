//! Thumbnail bytes on their way through the API (GEL-1034).
//!
//! When many people open a channel at once, each asks for the same few
//! pictures. A store connection per request then uses up the process's
//! files (1,024 by Docker's default), so requests for one thumbnail share a
//! single read, and at most [`READS`] run at a time. The bytes live only
//! while a request waits for them or sends them; nothing is kept for later.
//! Access is the caller's to check, for every request, before asking here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use axum::body::Bytes;
use tokio::sync::{OnceCell, Semaphore};

use crate::storage::{ObjectStore, StoreError};

/// Store reads at a time, over all thumbnails.
const READS: usize = 16;

type Picture = OnceCell<Vec<u8>>;

pub struct Thumbnails {
    sending: Mutex<HashMap<String, Weak<Picture>>>,
    reads: Semaphore,
}

impl Default for Thumbnails {
    fn default() -> Self {
        Self {
            sending: Mutex::default(),
            reads: Semaphore::new(READS),
        }
    }
}

/// A read picture as the owner of the bytes that a response sends.
struct Read(Arc<Picture>);

impl AsRef<[u8]> for Read {
    fn as_ref(&self) -> &[u8] {
        self.0.get().map_or(&[], Vec::as_slice)
    }
}

impl Thumbnails {
    /// The object at `key`. `version` tells apart what the media worker
    /// wrote there one after another.
    pub async fn get(
        &self,
        store: &ObjectStore,
        key: &str,
        version: i16,
    ) -> Result<Bytes, StoreError> {
        let picture = self.shared(format!("{key}@{version}"));
        picture
            .get_or_try_init(|| async {
                let _slot = self.reads.acquire().await;
                store.fetch(key).await.map(|(_, bytes)| bytes)
            })
            .await?;
        Ok(Bytes::from_owner(Read(picture)))
    }

    fn shared(&self, name: String) -> Arc<Picture> {
        let mut sending = self.sending.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(picture) = sending.get(&name).and_then(Weak::upgrade) {
            return picture;
        }
        sending.retain(|_, picture| picture.strong_count() > 0);
        let picture = Arc::new(Picture::new());
        sending.insert(name, Arc::downgrade(&picture));
        picture
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use futures_util::future::join_all;

    use super::*;
    use crate::config::{AttachmentDelivery, MinioConfig};

    /// A store whose answers wait until `open` has permits, and how many
    /// reads it saw and had open at once.
    async fn slow_store() -> (ObjectStore, Arc<Semaphore>, Arc<[AtomicUsize; 3]>) {
        let open = Arc::new(Semaphore::new(0));
        let counts: Arc<[AtomicUsize; 3]> = Arc::default();
        let (gate, seen) = (open.clone(), counts.clone());
        let router = axum::Router::new().fallback(move |uri: axum::http::Uri| {
            let (gate, seen) = (gate.clone(), seen.clone());
            async move {
                seen[0].fetch_add(1, Ordering::SeqCst);
                let now = seen[1].fetch_add(1, Ordering::SeqCst) + 1;
                seen[2].fetch_max(now, Ordering::SeqCst);
                let _open = gate.acquire().await;
                seen[1].fetch_sub(1, Ordering::SeqCst);
                if uri.path().ends_with("/gone") {
                    return Err(axum::http::StatusCode::NOT_FOUND);
                }
                Ok(uri.path().to_owned())
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let store = ObjectStore::from_minio(Some(&MinioConfig {
            public_endpoint: endpoint.clone(),
            endpoint,
            access_key: "gelabber".into(),
            secret_key: "gelabbergelabber".into(),
            bucket: "gelabber".into(),
            root_credentials: false,
            delivery: AttachmentDelivery::Redirect,
        }))
        .unwrap();
        (store, open, counts)
    }

    async fn reached(counts: &[AtomicUsize; 3], reads: usize) {
        while counts[0].load(Ordering::SeqCst) < reads {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    #[tokio::test]
    async fn a_crowd_shares_one_read_and_nothing_is_kept() {
        let (store, open, counts) = slow_store().await;
        let thumbs = Thumbnails::default();
        let crowd = join_all((0..200).map(|_| thumbs.get(&store, "att/a/t400", 1)));
        let (all, ()) = tokio::join!(crowd, async {
            reached(&counts, 1).await;
            open.add_permits(1000);
        });
        for bytes in &all {
            assert_eq!(bytes.as_ref().unwrap().as_ref(), b"/gelabber/att/a/t400");
        }
        assert_eq!(counts[0].load(Ordering::SeqCst), 1);
        // While one is still being sent, a late one joins it.
        thumbs.get(&store, "att/a/t400", 1).await.unwrap();
        assert_eq!(counts[0].load(Ordering::SeqCst), 1);
        drop(all);
        thumbs.get(&store, "att/a/t400", 1).await.unwrap();
        assert_eq!(counts[0].load(Ordering::SeqCst), 2);
        thumbs.get(&store, "att/b/t400", 1).await.unwrap();
        assert_eq!(thumbs.sending.lock().unwrap().len(), 1, "no names pile up");
    }

    #[tokio::test]
    async fn different_pictures_never_open_more_than_the_allowed_reads() {
        let (store, open, counts) = slow_store().await;
        let thumbs = Thumbnails::default();
        let keys: Vec<String> = (0..100).map(|n| format!("att/{n}/t800")).collect();
        let crowd = join_all(keys.iter().map(|key| thumbs.get(&store, key, 1)));
        let (all, ()) = tokio::join!(crowd, async {
            reached(&counts, READS).await;
            open.add_permits(1000);
        });
        for (key, bytes) in keys.iter().zip(all) {
            assert_eq!(bytes.unwrap(), format!("/gelabber/{key}"));
        }
        assert_eq!(counts[2].load(Ordering::SeqCst), READS);
    }

    #[tokio::test]
    async fn a_failed_read_is_no_answer_for_the_next_request() {
        let (store, open, _) = slow_store().await;
        open.add_permits(1000);
        let thumbs = Thumbnails::default();
        let gone = thumbs.get(&store, "att/gone", 1).await;
        assert!(matches!(gone, Err(StoreError::NotFound)), "{gone:?}");
        let memory = ObjectStore::memory();
        memory.put("att/gone", "image/jpeg", vec![7]).await.unwrap();
        assert_eq!(
            thumbs.get(&memory, "att/gone", 1).await.unwrap().as_ref(),
            [7]
        );
    }
}
