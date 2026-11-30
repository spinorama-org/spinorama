//! Carry the most recent native launch request to the app window.

use std::sync::OnceLock;
use tokio::sync::watch;

pub(crate) enum Launch {
    Website(String),
    #[cfg(any(target_os = "android", target_os = "ios"))]
    Session(crate::ActivitySession),
}

fn requests() -> &'static watch::Sender<Option<Launch>> {
    static REQUESTS: OnceLock<watch::Sender<Option<Launch>>> = OnceLock::new();
    REQUESTS.get_or_init(|| watch::channel(None).0)
}

/// Queues an incoming URL even when the app window has yet to open.
pub fn deliver_website_url(url: String) {
    // Generous room for encoded measurement names and query parameters.
    const MAX_URL_BYTES: usize = 16_384;
    if !url.is_empty() && url.len() <= MAX_URL_BYTES {
        requests().send_replace(Some(Launch::Website(url)));
    }
}

/// Queues the restored view for the mobile app window.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn deliver_activity_session(session: crate::ActivitySession) {
    requests().send_replace(Some(Launch::Session(session)));
}

pub(crate) fn subscribe() -> watch::Receiver<Option<Launch>> {
    requests().subscribe()
}

pub(crate) fn take() -> Option<Launch> {
    let mut next = None;
    requests().send_if_modified(|pending| {
        next = pending.take();
        next.is_some()
    });
    next
}
