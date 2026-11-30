// Rust guideline compliant 2026-10-09

#![cfg(not(target_family = "wasm"))]

use spinorama_native_ui::api::Runtime;
use std::{future::pending, sync::mpsc, task::Context, task::Waker, time::Duration};

struct NotifyOnDrop(mpsc::Sender<()>);

impl Drop for NotifyOnDrop {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

#[test]
fn dropping_a_started_request_releases_its_work() {
    let runtime = Runtime::new();
    let (started, wait_for_start) = mpsc::channel();
    let (dropped, wait_for_drop) = mpsc::channel();
    let mut request = Box::pin(runtime.spawn(async move {
        let _lifetime = NotifyOnDrop(dropped);
        started.send(()).unwrap();
        pending::<()>().await;
    }));

    let timeout = Duration::from_secs(2);
    assert!(
        request
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    wait_for_start
        .recv_timeout(timeout)
        .expect("request started");
    drop(request);
    wait_for_drop
        .recv_timeout(timeout)
        .expect("request work was dropped");
}
