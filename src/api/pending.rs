//! Host-owned read requests. The timer wakes the originating window. Dropping the
//! handle on a scope or revision change cancels the request and its result.
use super::*;

struct PendingRead {
    timer: String,
    handle: host::PendingResponse,
    retry: Option<(crate::auth::Session, HttpRequest)>,
}

impl PendingRead {
    pub fn poll(&mut self) -> Option<Result<HttpResponse, SendError>> {
        let response = match self.handle.poll()? {
            Ok(response) => response,
            Err(e) => return Some(Err(SendError::Transport(e))),
        };
        if response.status == 401
            && let Some((session, request)) = self.retry.take()
        {
            if let Err(e) = session.refresh_pending() {
                return Some(Err(SendError::BeforeSend(e)));
            }
            match host::start_fetch(&request, Some(&self.timer)) {
                Ok(handle) => {
                    self.handle = handle;
                    return None;
                }
                Err(e) => return Some(Err(SendError::BeforeSend(e.to_string()))),
            }
        }
        Some(Ok(response))
    }
}

impl Connection {
    fn start_read(&self, path: &str, body: Option<&str>, timer: &str) -> ResultOf<PendingRead> {
        let mut request = build_request(path, body.map(|b| ("POST", b)), *self)?;
        let session = if *self == Connection::Browser {
            crate::auth::prepare()?
        } else {
            None
        };
        request.timeout_ms = Some(HTTP_TIMEOUT_MS);
        let handle = host::start_fetch(&request, Some(timer)).map_err(|e| e.to_string())?;
        Ok(PendingRead {
            timer: timer.to_owned(),
            handle,
            retry: session.map(|s| (s, request)),
        })
    }

    pub(super) async fn response(
        &self,
        io: &Read,
        path: &str,
        body: Option<&str>,
    ) -> Result<HttpResponse, SendError> {
        if matches!(io, Read::Inline) {
            return send(path, body.map(|b| ("POST", b)), *self, Intent::Read);
        }
        let (_permit, timer) = io.acquire().await.map_err(SendError::BeforeSend)?;
        let mut pending = self
            .start_read(path, body, &timer)
            .map_err(SendError::BeforeSend)?;
        std::future::poll_fn(|_| {
            pending
                .poll()
                .map_or(std::task::Poll::Pending, std::task::Poll::Ready)
        })
        .await
    }

    pub(super) async fn lookup<T: DeserializeOwned>(
        &self,
        io: &Read,
        path: &str,
        body: Option<&str>,
    ) -> ResultOf<Option<T>> {
        #[cfg(any(test, feature = "preview"))]
        if *self == Connection::Sample {
            return lookup(path, body.map(|s| ("POST", s)), *self);
        }
        decode(self.response(io, path, body).await?, body.is_some())
    }
    pub(super) async fn read<T: DeserializeOwned>(
        &self,
        io: &Read,
        path: &str,
        body: Option<&str>,
    ) -> ResultOf<T> {
        self.lookup(io, path, body).await?.ok_or_else(not_found)
    }
}

impl Api {
    pub(crate) async fn read_checks(&self, io: &Read, mr: &Mr, pair: &Pair) -> ResultOf<Ci> {
        self.read_get(io, &Self::ci_path(mr, pair)).await
    }
    pub(super) async fn read<T: DeserializeOwned>(
        &self,
        io: &Read,
        path: &str,
        body: Option<&str>,
    ) -> ResultOf<T> {
        self.connection.read(io, path, body).await
    }
    pub(super) async fn read_get<T: DeserializeOwned>(&self, io: &Read, tail: &str) -> ResultOf<T> {
        self.read(io, &format!("{}/{tail}", self.root()), None)
            .await
    }
}
