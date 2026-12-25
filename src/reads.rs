//! Poll each read in its originating window. No view or editor is borrowed
//! across a network wait. Replacing a job drops all its host handles.
use crate::{ResultOf, host, tr, view};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    future::{Future, poll_fn},
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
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
    Association,
    Worktree,
    Duplicate,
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
    Probe,
    Tree,
    Discussion,
    Drafts,
    Checks,
    WarmPage,
    WarmDetail,
    Background(u32),
}

// Leave time to deliver a failure before the WebView expires the request at 65 s.
// HTTP timeouts alone do not bound a chain of reads or the wait for a permit.
const READ_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Default)]
struct Timing {
    active: Duration,
    network: Duration,
    waiting: Option<Instant>,
    requests: Rc<Cell<u32>>,
    in_flight: Rc<Cell<usize>>,
    waiting_for_slot: Rc<Cell<bool>>,
}

// The host routes timer events to the scheduling window. Share a wakeup
// there, keeping tab-only requests isolated when no window nonce is known.
struct Retry(String);

impl Drop for Retry {
    fn drop(&mut self) {
        host::cancel_schedule(&self.0);
    }
}

struct Job {
    timing: Timing,
    deadline: std::time::Instant,
    armed: bool,
    window: Option<[u32; 4]>,
    retry: Option<Rc<Retry>>,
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
        self.deliver(id, result, None)
    }
    fn deliver(
        &self,
        id: u32,
        result: ResultOf<Value>,
        timing: Option<&Timing>,
    ) -> Result<(), openidea_plugin::Error> {
        let mut reply = match result {
            Ok(data) => json!({"id":id,"data":data}),
            Err(error) => json!({"id":id,"error":error}),
        };
        if let Some(t) = timing {
            reply["timing"] = json!({"plugin":t.active.as_secs_f64()*1000.0,"network":t.network.as_secs_f64()*1000.0,"calls":t.requests.get()});
        }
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
                        | Lane::Drafts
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
            cancel_deadline(&timer);
            if notify {
                let result = match job.lane {
                    Lane::WarmPage | Lane::WarmDetail | Lane::Background(_) => Ok(Value::Null),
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
        let window = match self {
            Self::Inbox(key) => Some(key.window),
            Self::Clone(window) => Some(*window),
            Self::Tab(..) => None,
        };
        self.start_in(window, lane, id, run)
    }
    pub(crate) fn start_in<F>(
        &self,
        window: Option<[u32; 4]>,
        lane: Lane,
        id: u32,
        run: impl FnOnce(Read) -> F,
    ) where
        F: Future<Output = ResultOf<Value>> + 'static,
    {
        self.cancel(std::slice::from_ref(&lane));
        let timer = match getrandom::u64() {
            Ok(n) => format!("read-{n:016x}"),
            Err(e) => return self.reply(id, Err(e.to_string())),
        };
        let timing = Timing::default();
        let future = Box::pin(run(Read::Deferred {
            timer: timer.clone(),
            serial: timing.requests.clone(),
            in_flight: timing.in_flight.clone(),
            waiting_for_slot: timing.waiting_for_slot.clone(),
        }));
        let job = Job {
            timing,
            deadline: std::time::Instant::now() + READ_LIMIT,
            armed: false,
            window,
            retry: None,
            owner: self.clone(),
            lane,
            id,
            future,
        };
        advance(timer, job, false);
    }
}

fn cancel_deadline(timer: &str) {
    host::cancel_schedule(&format!("{timer}:deadline"));
}

impl Job {
    fn arm(&mut self, timer: &str) -> Result<(), openidea_plugin::Error> {
        // Only jobs holding one of the four HTTP slots need their own alarm.
        // Queued jobs check the same absolute deadline on every retry.
        if self.timing.in_flight.get() > 0 {
            self.timing.waiting = Some(Instant::now());
            if !self.armed {
                let ms = self
                    .deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis() as u32;
                host::schedule(&format!("{timer}:deadline"), ms.max(250))?;
                self.armed = true;
            }
        } else if self.armed {
            cancel_deadline(timer);
            self.armed = false;
        }
        if !self.timing.waiting_for_slot.get() {
            self.retry = None;
        } else if self.retry.is_none() {
            self.retry = JOBS.with_borrow(|jobs| {
                jobs.values()
                    .filter(|j| match self.window {
                        Some(window) => j.window == Some(window),
                        None => j.owner == self.owner,
                    })
                    .find_map(|j| j.retry.clone())
            });
            if self.retry.is_none() {
                let id = format!("wait-{timer}");
                host::schedule(&id, 250)?;
                self.retry = Some(Rc::new(Retry(id)));
            }
        }
        Ok(())
    }
}

fn advance(timer: String, mut job: Job, cancelled: bool) {
    let start = Instant::now();
    if let Some(waiting) = job.timing.waiting.take() {
        job.timing.network += start.saturating_duration_since(waiting);
    }
    let result = if cancelled {
        Err(tr("Loading cancelled", "已取消加载").into())
    } else if std::time::Instant::now() >= job.deadline {
        timeout()
    } else {
        job.timing.waiting_for_slot.set(false);
        let status = poll(job.future.as_mut());
        job.timing.active += start.elapsed();
        match status {
            Poll::Pending => {
                if let Err(e) = job.arm(&timer) {
                    cancel_deadline(&timer);
                    job.owner.reply(job.id, Err(e.to_string()));
                    return;
                }
                JOBS.with_borrow_mut(|jobs| jobs.insert(timer, job));
                return;
            }
            Poll::Ready(result) => result,
        }
    };
    cancel_deadline(&timer);
    if let Err(e) = job.owner.deliver(job.id, result, Some(&job.timing)) {
        host::log(openidea_plugin::LogLevel::Warn, &e.to_string());
    }
}

fn timeout() -> ResultOf<Value> {
    Err(tr(
        "Codeup timed out. Refresh to retry.",
        "云效请求超时，请刷新重试。",
    )
    .into())
}

#[cfg(test)]
pub(crate) fn expire_queued_read(id: u32) {
    JOBS.with_borrow_mut(|jobs| {
        let job = jobs
            .values_mut()
            .find(|j| j.id == id && j.retry.is_some())
            .unwrap();
        job.deadline = Instant::now();
    });
}

pub(crate) fn wake(id: &str, cancelled: bool) {
    if id.starts_with("wait-") {
        let mut queued = JOBS.with_borrow_mut(|jobs| {
            let mut queued = Vec::new();
            for (timer, job) in jobs {
                if job.retry.as_ref().is_some_and(|r| r.0 == id) {
                    job.retry = None;
                    queued.push((job.deadline, timer.clone()));
                }
            }
            queued
        });
        queued.sort_unstable();
        for (_, timer) in queued {
            wake(&timer, false);
        }
        return;
    }
    let timer = id.split(':').next().unwrap_or(id);
    if let Some((timer, job)) = JOBS.with_borrow_mut(|jobs| jobs.remove_entry(timer)) {
        if id.ends_with(":deadline") {
            cancel_deadline(&timer);
            job.owner.reply(job.id, timeout());
        } else {
            advance(timer, job, cancelled);
        }
    }
}

pub(crate) enum Read {
    Inline,
    Deferred {
        timer: String,
        serial: Rc<Cell<u32>>,
        in_flight: Rc<Cell<usize>>,
        waiting_for_slot: Rc<Cell<bool>>,
    },
}

pub(crate) struct Permit(Rc<Cell<usize>>);
impl Drop for Permit {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
        ACTIVE.set(ACTIVE.get() - 1)
    }
}

impl Read {
    #[cfg(test)]
    pub(crate) fn deferred(timer: String) -> Self {
        Self::Deferred {
            timer,
            serial: Default::default(),
            in_flight: Default::default(),
            waiting_for_slot: Default::default(),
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
        let Self::Deferred {
            timer,
            serial,
            in_flight,
            waiting_for_slot,
        } = self
        else {
            return Err("Missing completion timer".into());
        };
        // Keep half the host's eight slots free. A saturated window must wake
        // itself, since another window's completion cannot deliver its reply.
        poll_fn(|_| {
            if ACTIVE.get() < 4 {
                ACTIVE.set(ACTIVE.get() + 1);
                serial.set(serial.get() + 1);
                in_flight.set(in_flight.get() + 1);
                Poll::Ready(Ok((
                    Permit(in_flight.clone()),
                    format!("{timer}:{}", serial.get()),
                )))
            } else {
                waiting_for_slot.set(true);
                Poll::Pending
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
