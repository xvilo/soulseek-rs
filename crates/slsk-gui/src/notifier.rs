//! Native notifications. Clicking one opens what it is about on macOS and
//! Linux; Windows toasts only show.

use std::sync::Once;
#[cfg(not(target_os = "windows"))]
use std::sync::atomic::{AtomicUsize, Ordering};

use slsk_core::alert::Alert;
use tokio::sync::oneshot;

/// A notification nobody clicks keeps a thread waiting until it closes,
/// which on macOS can be never; past this many they are only shown.
#[cfg(not(target_os = "windows"))]
const MAX_WAITING: usize = 8;
#[cfg(not(target_os = "windows"))]
static WAITING: AtomicUsize = AtomicUsize::new(0);
static PREPARE: Once = Once::new();

/// Shows `alert` from a thread of its own, since showing can block. The
/// receiver resolves when the user clicks the notification.
pub fn show(alert: &Alert) -> oneshot::Receiver<()> {
    let (clicked, receiver) = oneshot::channel();
    let mut notification = notify_rust::Notification::new();
    notification
        .appname("Seek")
        .summary(&alert.title)
        .body(&alert.body);
    // freedesktop servers report a click on the body only as this action.
    #[cfg(all(unix, not(target_os = "macos")))]
    notification.action("default", "Open");
    std::thread::spawn(move || {
        PREPARE.call_once(prepare);
        let handle = match notification.show() {
            Ok(handle) => handle,
            Err(err) => {
                eprintln!("could not show a notification: {err}");
                return;
            }
        };
        wait_for_click(handle, clicked);
    });
    receiver
}

#[cfg(not(target_os = "windows"))]
fn wait_for_click(handle: notify_rust::NotificationHandle, clicked: oneshot::Sender<()>) {
    if WAITING.fetch_add(1, Ordering::SeqCst) < MAX_WAITING {
        handle.wait_for_action(|action| {
            if action == "default" {
                let _ = clicked.send(());
            }
        });
    } else {
        drop(handle);
    }
    WAITING.fetch_sub(1, Ordering::SeqCst);
}

#[cfg(target_os = "windows")]
fn wait_for_click(handle: notify_rust::NotificationHandle, _clicked: oneshot::Sender<()>) {
    drop(handle);
}

/// Inside `Seek.app` notifications carry its name and icon. Run from a
/// build folder there is no bundle, and macOS shows them as another app's.
fn prepare() {
    #[cfg(target_os = "macos")]
    if std::env::current_exe()
        .is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"))
    {
        let _ = notify_rust::set_application("org.soulseek-rs.Seek");
    }
}
