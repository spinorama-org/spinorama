//! Receives URL activations from macOS Launch Services.

// Rust guideline compliant 2026-10-09

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::NSApplicationWillFinishLaunchingNotification;
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter, NSObject,
};
use std::cell::Cell;

// Launch Services sends kAEGetURL as both the Internet event class and ID.
const GET_URL: u32 = u32::from_be_bytes(*b"GURL");
// keyDirectObject contains the URL string.
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SpinoramaUrlEventReceiver"]
    #[ivars = Cell<bool>]
    struct Receiver;

    impl Receiver {
        #[unsafe(method(applicationWillFinishLaunching:))]
        fn application_will_finish_launching(&self, _notification: &NSNotification) {
            let manager = NSAppleEventManager::sharedAppleEventManager();
            // SAFETY: The selector matches Foundation's two-descriptor
            // callback signature. UrlHandler retains self until unregistration.
            unsafe {
                let _: () = msg_send![
                    &*manager,
                    setEventHandler: self,
                    andSelector: sel!(handleGetUrl:withReplyEvent:),
                    forEventClass: GET_URL,
                    andEventID: GET_URL
                ];
            }
            self.ivars().set(true);
        }

        #[unsafe(method(handleGetUrl:withReplyEvent:))]
        fn handle_get_url(
            &self,
            event: &NSAppleEventDescriptor,
            _reply: Option<&NSAppleEventDescriptor>,
        ) {
            // SAFETY: Foundation takes an AEKeyword (u32) and returns an optional
            // autoreleased NSAppleEventDescriptor.
            let descriptor: Option<Retained<NSAppleEventDescriptor>> =
                unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
            if let Some(url) = descriptor.and_then(|descriptor| descriptor.stringValue()) {
                crate::deliver_website_url(url.to_string());
            }
        }
    }
);

pub(super) struct UrlHandler {
    notifications: Retained<NSNotificationCenter>,
    receiver: Retained<Receiver>,
}

/// Integrates URL handling into the AppKit launch sequence.
pub(super) fn register() -> Option<UrlHandler> {
    let mtm = MainThreadMarker::new()?;
    let notifications = NSNotificationCenter::defaultCenter();
    // SAFETY: Receiver inherits NSObject's initializer and its Rust ivars are initialized.
    let receiver: Retained<Receiver> = unsafe {
        msg_send![
            super(Receiver::alloc(mtm).set_ivars(Cell::new(false))),
            init
        ]
    };
    // AppKit installs its default handlers during initialization. Register our
    // handler after that and before AppKit delivers the launch event.
    // SAFETY: NSApplication posts this notification on the main thread and the
    // receiver implements the selector with the notification's signature.
    unsafe {
        notifications.addObserver_selector_name_object(
            &receiver,
            sel!(applicationWillFinishLaunching:),
            Some(NSApplicationWillFinishLaunchingNotification),
            None,
        );
    }
    Some(UrlHandler {
        notifications,
        receiver,
    })
}

impl Drop for UrlHandler {
    fn drop(&mut self) {
        // SAFETY: The retained receiver is the registered notification observer.
        unsafe {
            self.notifications.removeObserver(&self.receiver);
        }
        if self.receiver.ivars().get() {
            let manager = NSAppleEventManager::sharedAppleEventManager();
            // SAFETY: Foundation takes the same class and ID used during registration.
            unsafe {
                let _: () = msg_send![
                    &*manager,
                    removeEventHandlerForEventClass: GET_URL,
                    andEventID: GET_URL
                ];
            }
        }
    }
}
