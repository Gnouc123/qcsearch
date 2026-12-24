//! Nối với dịch vụ từ luồng nền, để cửa sổ không bao giờ phải chờ.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use qc_core::protocol::{Ask, Request};
use qc_service::pipe::Client;

use crate::mail::{Event, Mailbox};

/// Việc chờ gửi. Mỗi loại chỉ giữ yêu cầu mới nhất.
#[derive(Default)]
struct Slot {
    connect: bool,
    search: Option<Request>,
    status: Option<Request>,
    usage: Option<Request>,
    scope: Option<Request>,
    client: Option<Arc<Client>>,
}

#[derive(Default)]
struct Shared {
    slot: Mutex<Slot>,
    changed: Condvar,
}

impl Shared {
    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Bỏ kết nối `client` và báo cho cửa sổ, đúng một lần.
    fn lose(&self, client: &Arc<Client>, mail: &Mailbox) {
        let mut slot = self.slot();
        if slot.client.as_ref().is_some_and(|c| Arc::ptr_eq(c, client)) {
            slot.client = None;
            mail.post(Event::Lost);
        }
    }
}

pub struct Link(Arc<Shared>);

impl Link {
    pub fn new(pipe: String, mail: Arc<Mailbox>) -> Self {
        let shared = Arc::new(Shared::default());
        let link = Self(Arc::clone(&shared));
        std::thread::spawn(move || send_all(&pipe, &shared, &mail));
        link
    }

    fn put(&self, change: impl FnOnce(&mut Slot)) {
        change(&mut self.0.slot());
        self.0.changed.notify_one();
    }

    /// Thử nối. Thành công thì cửa sổ nhận [`Event::Connected`].
    pub fn connect(&self) {
        self.put(|s| s.connect = true);
    }

    pub fn send(&self, request: Request) {
        self.put(|s| match request.body {
            Ask::Search { .. } | Ask::Content { .. } | Ask::Similar { .. } => s.search = Some(request),
            Ask::Usage(_) => s.usage = Some(request),
            // Lời hỏi không được thay lời đổi chưa kịp gửi.
            Ask::Scope(None) if s.scope.is_some() => {}
            Ask::Scope(_) => s.scope = Some(request),
            Ask::Status => s.status = Some(request),
        });
    }
}

fn send_all(pipe: &str, shared: &Arc<Shared>, mail: &Arc<Mailbox>) {
    loop {
        let idle = |s: &mut Slot| {
            !s.connect && s.search.is_none() && s.status.is_none() && s.usage.is_none() && s.scope.is_none()
        };
        let mut slot = shared.changed.wait_while(shared.slot(), idle).unwrap_or_else(|e| e.into_inner());
        let connect = std::mem::take(&mut slot.connect);
        let requests = [slot.usage.take(), slot.search.take(), slot.scope.take(), slot.status.take()];
        let client = slot.client.clone();
        drop(slot);
        let Some(client) = client else {
            // Yêu cầu gửi khi chưa nối thì bỏ: cửa sổ sẽ hỏi lại sau khi nối.
            if connect && let Ok(client) = Client::connect(pipe) {
                let client = Arc::new(client);
                shared.slot().client = Some(Arc::clone(&client));
                mail.post(Event::Connected);
                let (shared, mail) = (Arc::clone(shared), Arc::clone(mail));
                std::thread::spawn(move || {
                    while let Ok(r) = client.wait() {
                        mail.post(Event::Answer(r));
                    }
                    shared.lose(&client, &mail);
                });
            }
            continue;
        };
        if requests.iter().flatten().any(|r| client.send(r).is_err()) {
            shared.lose(&client, mail);
        }
    }
}
