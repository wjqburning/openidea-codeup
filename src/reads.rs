//! Poll each read in its originating window. No view or editor is borrowed
//! across a network wait. Replacing a job drops all its host handles.
use crate::{ResultOf, host, tr, view};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    future::{Future, poll_fn},
    pin::Pin,
    task::{Context, Poll, Waker},
};

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Owner {
    Inbox(view::inbox::PaneId),
    Clone([u32; 4]),
    Tab(&'static str, String),
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Lane {
    List,
    Picker,
    Monitor,
    InitialBranches,
    Branches,
    RecentReviewers,
    Templates,
    CommitHistory,
    CommitPreview,
    AttachedLabels,
    LinkedItem(String),
    Relation(String),
    Members,
    Labels,
    Compare,
    Detail,
    Tree,
    Discussion,
    Checks,
    Background(u32),
}

// Leave time to deliver a failure before the WebView expires the request at 65 s.
// HTTP timeouts alone do not bound a chain of reads or the wait for a permit.
const READ_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

struct Job {
    deadline: std::time::Instant,
    armed: bool,
    owner: Owner,
    lane: Lane,
    id: u32,
    future: Pin<Box<dyn Future<Output = ResultOf<Value>>>>,
}
thread_local! {
    static JOBS: RefCell<HashMap<String,Job>> = RefCell::new(HashMap::new());
    static ACTIVE: Cell<usize> = const {Cell::new(0)};
}

pub(crate) fn poll<F: Future + ?Sized>(future: Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}

// The same parsers and validation also serve the offline sample and synchronous
// callers that must validate a write within its invocation.
pub(crate) fn immediate<T>(future: impl Future<Output = ResultOf<T>>) -> ResultOf<T> {
    match poll(std::pin::pin!(future)) {
        Poll::Ready(value) => value,
        Poll::Pending => Err("Unexpected pending read in synchronous invocation".into()),
    }
}

impl Owner {
    pub(crate) fn send_reply(
        &self,
        id: u32,
        result: ResultOf<Value>,
    ) -> Result<(), openidea_plugin::Error> {
        let mut reply = match result {
            Ok(data) => json!({"id":id,"data":data}),
            Err(error) => json!({"id":id,"error":error}),
        };
        let (view, window) = match self {
            Self::Clone(window) => (view::clone::VIEW, window),
            Self::Inbox(key) => (view::inbox::VIEW, &key.window),
            Self::Tab(tab, key) => return view::send_reply(tab, key, id, reply),
        };
        // Request IDs restart at one whenever a view mounts.
        reply["window"] = json!(window);
        host::post_view_message(view, &reply.to_string())
    }
    pub(crate) fn reply(&self, id: u32, result: ResultOf<Value>) {
        if let Err(e) = self.send_reply(id, result) {
            host::log(openidea_plugin::LogLevel::Warn, &e.to_string());
        }
    }
    pub(crate) fn cancel(&self, lanes: &[Lane]) {
        self.cancel_matching(
            |lane| lanes.is_empty() || lanes.contains(lane),
            !lanes.is_empty(),
        )
    }
    pub(crate) fn invalidate_metadata(&self) {
        self.cancel_matching(
            |lane| {
                matches!(
                    lane,
                    Lane::CommitHistory
                        | Lane::AttachedLabels
                        | Lane::LinkedItem(_)
                        | Lane::Relation(_)
                )
            },
            true,
        )
    }
    fn cancel_matching(&self, matches: impl Fn(&Lane) -> bool, notify: bool) {
        let old = JOBS.with_borrow_mut(|jobs| {
            jobs.extract_if(|_, job| job.owner == *self && matches(&job.lane))
                .collect::<Vec<_>>()
        });
        for (timer, job) in old {
            cancel_timers(&timer);
            if notify {
                let result = match job.lane {
                    Lane::Background(_) => Ok(Value::Null),
                    _ => Err(tr("Request superseded", "请求已被替换").into()),
                };
                self.reply(job.id, result);
            }
        }
    }
    pub(crate) fn start<F>(&self, lane: Lane, id: u32, run: impl FnOnce(Read) -> F)
    where
        F: Future<Output = ResultOf<Value>> + 'static,
    {
        self.cancel(std::slice::from_ref(&lane));
        let timer = match getrandom::u64() {
            Ok(n) => format!("read-{n:016x}"),
            Err(e) => return self.reply(id, Err(e.to_string())),
        };
        let future = Box::pin(run(Read::deferred(timer.clone())));
        let job = Job {
            deadline: std::time::Instant::now() + READ_LIMIT,
            armed: false,
            owner: self.clone(),
            lane,
            id,
            future,
        };
        advance(timer, job, false);
    }
}

fn cancel_timers(timer: &str) {
    host::cancel_schedule(timer);
    host::cancel_schedule(&format!("{timer}:deadline"));
}

fn advance(timer: String, mut job: Job, cancelled: bool) {
    let result = if cancelled {
        Err(tr("Loading cancelled", "已取消加载").into())
    } else if std::time::Instant::now() >= job.deadline {
        timeout()
    } else {
        match poll(job.future.as_mut()) {
            Poll::Pending => {
                if !job.armed {
                    let ms = job
                        .deadline
                        .saturating_duration_since(std::time::Instant::now())
                        .as_millis() as u32;
                    if let Err(e) = host::schedule(&format!("{timer}:deadline"), ms.max(250)) {
                        cancel_timers(&timer);
                        job.owner.reply(job.id, Err(e.to_string()));
                        return;
                    }
                    job.armed = true;
                }
                JOBS.with_borrow_mut(|jobs| jobs.insert(timer, job));
                return;
            }
            Poll::Ready(result) => result,
        }
    };
    cancel_timers(&timer);
    job.owner.reply(job.id, result);
}

fn timeout() -> ResultOf<Value> {
    Err(tr(
        "Codeup timed out. Refresh to retry.",
        "云效请求超时，请刷新重试。",
    )
    .into())
}

pub(crate) fn wake(id: &str, cancelled: bool) {
    let timer = id.split(':').next().unwrap_or(id);
    if let Some((timer, job)) = JOBS.with_borrow_mut(|jobs| jobs.remove_entry(timer)) {
        if id.ends_with(":deadline") {
            cancel_timers(&timer);
            job.owner.reply(job.id, timeout());
        } else {
            advance(timer, job, cancelled);
        }
    }
}

pub(crate) enum Read {
    Inline,
    Deferred { timer: String, serial: Cell<u32> },
}

pub(crate) struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        ACTIVE.set(ACTIVE.get() - 1)
    }
}

impl Read {
    pub(crate) fn deferred(timer: String) -> Self {
        Self::Deferred {
            timer,
            serial: Cell::new(0),
        }
    }
    pub(crate) fn task(&self, title: &str) -> ResultOf<Option<host::Task>> {
        let Some(timer) = self.timer() else {
            return Ok(None);
        };
        match host::begin_detached_task(timer, title) {
            Ok(task) => Ok(Some(task)),
            Err(openidea_plugin::Error::Invalid(message)) => {
                host::log(openidea_plugin::LogLevel::Warn, &message);
                Ok(None)
            }
            Err(e) => Err(e.to_string()),
        }
    }

    pub(crate) fn timer(&self) -> Option<&str> {
        match self {
            Self::Inline => None,
            Self::Deferred { timer, .. } => Some(timer),
        }
    }

    pub(crate) async fn acquire(&self) -> ResultOf<(Permit, String)> {
        let Self::Deferred { timer, serial } = self else {
            return Err("Missing completion timer".into());
        };
        // Keep half the host's eight slots free. A saturated window must wake
        // itself, since another window's completion cannot deliver its reply.
        poll_fn(|_| {
            if ACTIVE.get() < 4 {
                ACTIVE.set(ACTIVE.get() + 1);
                serial.set(serial.get() + 1);
                Poll::Ready(Ok((Permit, format!("{timer}:{}", serial.get()))))
            } else {
                match host::schedule(timer, 250) {
                    Ok(()) => Poll::Pending,
                    Err(e) => Poll::Ready(Err(e.to_string())),
                }
            }
        })
        .await
    }
}

pub(crate) async fn join<A, B>(
    a: impl Future<Output = ResultOf<A>>,
    b: impl Future<Output = ResultOf<B>>,
) -> ResultOf<(A, B)> {
    let mut a = std::pin::pin!(a);
    let mut b = std::pin::pin!(b);
    let (mut x, mut y) = (None, None);
    poll_fn(|cx| {
        if x.is_none()
            && let Poll::Ready(value) = a.as_mut().poll(cx)
        {
            x = Some(value?);
        }
        if y.is_none()
            && let Poll::Ready(value) = b.as_mut().poll(cx)
        {
            y = Some(value?);
        }
        if x.is_some() && y.is_some() {
            Poll::Ready(Ok((x.take().unwrap(), y.take().unwrap())))
        } else {
            Poll::Pending
        }
    })
    .await
}
