//! Bounded, in-memory reads. Immutable file content can outlive a comparison.
//! Mutable MR data is only for reopening a tab, never for write preconditions.
use super::{Api, Connection, Mr, Patch, has_blob_identity};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

const MAX_BLOBS: usize = 32;
const MAX_BLOB_BYTES: usize = 4 * 1024 * 1024;
const MAX_REVIEWS: usize = 8;
const REVIEW_TTL: Duration = Duration::from_secs(60);

struct Scope {
    org: String,
    uid: String,
    connection: Connection,
    repo: u64,
}

impl Scope {
    fn new(api: &Api, repo: u64) -> Self {
        Self {
            org: api.org.clone(),
            uid: api.uid.clone(),
            connection: api.connection,
            repo,
        }
    }

    fn matches(&self, api: &Api, repo: u64) -> bool {
        self.repo == repo
            && self.org == api.org
            && self.uid == api.uid
            && self.connection == api.connection
    }
}

struct FileContent {
    scope: Scope,
    id: String,
    text: String,
}

#[derive(Clone)]
pub(crate) struct CachedReview {
    pub mr: Mr,
    // A direct MR link already resolved the detail endpoint before the tab opened.
    pub patches: Option<Vec<Patch>>,
}

struct Snapshot {
    scope: Scope,
    loaded: Instant,
    review: CachedReview,
}

thread_local! {
    static EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static READS: RefCell<Vec<(Scope, Weak<Cell<bool>>)>> = const { RefCell::new(Vec::new()) };
    static BLOBS: RefCell<Vec<FileContent>> = const { RefCell::new(Vec::new()) };
    static REVIEWS: RefCell<Vec<Snapshot>> = const { RefCell::new(Vec::new()) };
}

impl Api {
    pub(super) fn cached_blob(&self, repo: u64, id: &str) -> Option<String> {
        BLOBS.with_borrow_mut(|files| {
            let pos = files
                .iter()
                .position(|f| f.id == id && f.scope.matches(self, repo))?;
            files[pos..].rotate_left(1);
            Some(files.last()?.text.clone())
        })
    }

    pub(super) fn remember_blob(&self, repo: u64, id: &str, text: &str) {
        if !has_blob_identity(id) || text.len() > MAX_BLOB_BYTES {
            return;
        }
        BLOBS.with_borrow_mut(|files| {
            files.retain(|file| file.id != id || !file.scope.matches(self, repo));
            let mut bytes = text.len();
            let keep = files
                .iter()
                .rev()
                .take(MAX_BLOBS - 1)
                .take_while(|f| {
                    bytes += f.text.len();
                    bytes <= MAX_BLOB_BYTES
                })
                .count();
            files.drain(..files.len() - keep);
            files.push(FileContent {
                scope: Scope::new(self, repo),
                id: id.to_owned(),
                text: text.to_owned(),
            });
        });
    }

    pub(crate) fn cached_review(&self, shown: &Mr) -> Option<CachedReview> {
        if self.repo != shown.target_project_id {
            return None;
        }
        REVIEWS.with_borrow_mut(|items| {
            items.retain(|item| item.loaded.elapsed() < REVIEW_TTL);
            let pos = items.iter().position(|item| {
                item.scope.matches(self, shown.target_project_id) && item.review.mr == *shown
            })?;
            if items[pos].review.patches.is_none() {
                return Some(items.remove(pos).review);
            }
            items[pos..].rotate_left(1);
            Some(items.last()?.review.clone())
        })
    }

    pub(super) fn forget_review(&self, mr: &Mr) {
        REVIEWS.with_borrow_mut(|items| {
            items.retain(|item| {
                !item.scope.matches(self, mr.target_project_id)
                    || item.review.mr.local_id != mr.local_id
            });
        });
    }

    pub(crate) fn remember_review(&self, mr: &Mr, patches: Option<&[Patch]>) {
        self.forget_review(mr);
        REVIEWS.with_borrow_mut(|items| {
            if items.len() == MAX_REVIEWS {
                items.remove(0);
            }
            items.push(Snapshot {
                scope: Scope::new(self, mr.target_project_id),
                loaded: Instant::now(),
                review: CachedReview {
                    mr: mr.clone(),
                    patches: patches.map(<[Patch]>::to_vec),
                },
            });
        });
    }

    // Speculative reads in other panes may still be in flight during a write.
    pub(crate) fn review_epoch() -> u64 {
        EPOCH.get()
    }

    // Unlike speculative reads, foreground operations in unrelated repositories
    // must not be interrupted. Only live requests hold a strong reference.
    pub(crate) fn watch_reviews(&self) -> Rc<Cell<bool>> {
        let invalidated = Rc::new(Cell::new(false));
        READS.with_borrow_mut(|rows| {
            rows.retain(|(_, flag)| flag.strong_count() != 0);
            rows.push((Scope::new(self, self.repo), Rc::downgrade(&invalidated)));
        });
        invalidated
    }

    // Foreground reads must finish on one side of a write. Repeat a superseded
    // read once, within the original job's deadline. Never replay a mutation.
    pub(crate) async fn current_read<T, E: From<String>, F: Future<Output = Result<T, E>>>(
        &self,
        mut read: impl FnMut() -> F,
    ) -> Result<T, E> {
        let invalidated = self.watch_reviews();
        for _ in 0..2 {
            let result = read().await;
            if !invalidated.replace(false) {
                return result;
            }
        }
        Err(crate::actions::stale().into())
    }

    pub(crate) fn invalidate_reviews(&self) {
        EPOCH.set(EPOCH.get().wrapping_add(1));
        READS.with_borrow(|rows| {
            for (scope, flag) in rows {
                if scope.matches(self, self.repo)
                    && let Some(flag) = flag.upgrade()
                {
                    flag.set(true);
                }
            }
        });
        REVIEWS.with_borrow_mut(|items| items.retain(|item| !item.scope.matches(self, self.repo)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        actions,
        model::{ListQuery, Pair},
        tests::wire,
    };
    use openidea_plugin::HttpResponse;
    use serde_json::json;

    fn response(id: &str, content: &str) -> HttpResponse {
        HttpResponse {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&json!({"blobId":id,"encoding":"text","content":content}))
                .unwrap(),
        }
    }

    #[test]
    fn verified_blobs_follow_content_across_versions_but_never_cross_scopes() {
        let (host, api) = wire();
        let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
        let patches = api.patches(&mr).unwrap();
        let pair = Pair::latest(&patches).unwrap();
        let mut file = api.tree(&mr, &pair).unwrap().remove(0);
        file.old_object_id = Some("a".repeat(40));
        file.new_object_id = Some("b".repeat(40));
        host.on_fetch(|req| {
            let (id, text) = if req.url.ends_with("ref=target") {
                ("a", "original")
            } else {
                ("b", "new")
            };
            Ok(response(&id.repeat(40), text))
        });
        let start = host.requests().len();
        let text = api.diff(&mr, pair.range(), &file).unwrap();
        assert_eq!(text.left.as_deref(), Some("original"));
        assert_eq!(text.right.as_deref(), Some("new"));
        assert_eq!(host.requests().len(), start + 2);
        file.renamed_file = true;
        file.new_path = Some("renamed.ts".into());
        let other = Pair::select(&patches, "s1", "s2").unwrap();
        assert_eq!(api.diff(&mr, other.range(), &file).unwrap(), text);
        assert_eq!(host.requests().len(), start + 2);

        file.new_file = true;
        let mut fork = mr.clone();
        fork.source_project_id = 9;
        api.diff(&fork, other.range(), &file).unwrap();
        assert!(
            host.requests()
                .last()
                .unwrap()
                .url
                .contains("/repositories/9/files/")
        );
        let mut account = api.clone();
        account.uid = "second".into();
        account.diff(&mr, other.range(), &file).unwrap();
        let mut org = api.clone();
        org.org = "other".into();
        org.diff(&mr, other.range(), &file).unwrap();
        assert_eq!(host.requests().len(), start + 5);
        file.new_path = None;
        assert!(api.diff(&mr, other.range(), &file).is_err());
    }

    #[test]
    fn mismatched_and_undecodable_blobs_never_enter_the_cache() {
        let (host, api) = wire();
        let id = "c".repeat(40);
        let read = || api.blob(7, "rev", Some("app.ts"), Some(&id), || Ok(Vec::new()));
        let start = host.requests().len();
        host.on_fetch(|_| Ok(response(&"d".repeat(40), "wrong")));
        assert!(read().is_err());
        assert!(api.cached_blob(7, &"d".repeat(40)).is_none());
        host.on_fetch(|_| Ok(response(&"c".repeat(40), "binary\0")));
        assert!(read().is_err());
        host.on_fetch(|_| Ok(response(&"c".repeat(40), "ok")));
        assert_eq!(read().unwrap(), "ok");
        assert_eq!(read().unwrap(), "ok");
        assert_eq!(host.requests().len(), start + 3);
    }

    #[test]
    fn blob_eviction_limits_both_entry_count_and_decoded_bytes() {
        let (_host, api) = wire();
        let key = |i: usize| format!("{i:040x}");
        for i in 1..=MAX_BLOBS {
            api.remember_blob(7, &key(i), "small");
        }
        assert!(api.cached_blob(7, &key(1)).is_some());
        api.remember_blob(7, &key(MAX_BLOBS + 1), "new");
        assert!(api.cached_blob(7, &key(2)).is_none());
        assert!(api.cached_blob(7, &key(1)).is_some());
        let large = "x".repeat(1024 * 1024);
        for i in 100..=104 {
            api.remember_blob(7, &key(i), &large);
        }
        assert!(api.cached_blob(7, &key(100)).is_none());
        assert!(api.cached_blob(7, &key(101)).is_some());
        assert!(api.cached_blob(7, &key(104)).is_some());
        api.remember_blob(7, &key(104), &large);
        api.remember_blob(7, &key(105), &"x".repeat(MAX_BLOB_BYTES + 1));
        assert!(api.cached_blob(7, &key(105)).is_none());
        assert!(api.cached_blob(7, &key(101)).is_some());
    }

    #[test]
    fn foreground_reads_ignore_other_repositories_and_retry_only_once() {
        let (_host, api) = wire();
        let mut other = api.clone();
        other.repo += 1;
        let active = api.watch_reviews();
        other.invalidate_reviews();
        assert!(!active.get());
        let mut calls = 0;
        let result = crate::reads::immediate(api.current_read(|| {
            calls += 1;
            api.invalidate_reviews();
            std::future::ready(Ok(()))
        }));
        assert_eq!(result.unwrap_err(), crate::actions::stale());
        assert_eq!(calls, 2);
        assert!(active.get());
    }

    #[test]
    fn unconfirmed_writes_discard_the_previous_snapshot() {
        let (host, api) = wire();
        let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
        api.remember_review(&mr, Some(&api.patches(&mr).unwrap()));
        host.on_fetch(|req| {
            if req.url.ends_with("/platform/user") {
                return Ok(HttpResponse {
                    status: 200,
                    headers: vec![],
                    body: br#"{"id":"me"}"#.to_vec(),
                });
            }
            assert_eq!(req.method, "PUT");
            Err(openidea_plugin::Error::Failed("timeout".into()))
        });
        assert!(api.set_resolved(&mr, "thread", "question", true).is_err());
        assert!(api.cached_review(&mr).is_none());
    }

    #[test]
    fn review_cache_expires_and_live_checks_do_not_use_or_extend_it() {
        let (host, api) = wire();
        let mr = api.list(&ListQuery::default(), 1).unwrap().rows.remove(0);
        let versions = api.patches(&mr).unwrap();
        api.remember_review(&mr, Some(&versions));
        let mut changed = mr.clone();
        changed.title.push('!');
        assert!(api.cached_review(&changed).is_none());
        let mut other = api.clone();
        other.uid.push('2');
        assert!(other.cached_review(&mr).is_none());
        assert!(api.cached_review(&mr).is_some());
        REVIEWS.with_borrow_mut(|items| items.last_mut().unwrap().loaded -= REVIEW_TTL);
        assert!(api.cached_review(&mr).is_none());
        api.remember_review(&mr, Some(&versions));
        let before = host.requests().len();
        let live = actions::current_request(&api, &mr).unwrap();
        actions::require_latest(&api, &live, &Pair::latest(&versions).unwrap()).unwrap();
        assert_eq!(host.requests().len(), before + 2);
        assert!(api.cached_review(&mr).is_none());
    }
}
