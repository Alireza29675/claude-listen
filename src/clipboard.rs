//! Writes the URL to the clipboard, marked so clipboard-history apps skip it.
//!
//! `org.nspasteboard.ConcealedType` is the shared convention (nspasteboard.org)
//! that Raycast, Maccy, Paste and others honour for passwords.

use std::sync::Arc;

pub trait Clipboard: Send + Sync {
    /// Writes `text` and returns the clipboard's change count after the write.
    fn write_concealed(&self, text: &str) -> Result<i64, String>;

    /// Clears the clipboard if it still holds what we wrote: nothing was copied
    /// since `change`, or the text is still `ours` (another app may re-write
    /// the same text, which bumps the change count).
    fn clear_if_ours(&self, change: i64, ours: &str);
}

pub fn system() -> Arc<dyn Clipboard> {
    Arc::new(SystemClipboard)
}

struct SystemClipboard;

#[cfg(target_os = "macos")]
impl Clipboard for SystemClipboard {
    fn write_concealed(&self, text: &str) -> Result<i64, String> {
        use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
        use objc2_foundation::{NSArray, NSString};

        objc2::rc::autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            let concealed = NSString::from_str("org.nspasteboard.ConcealedType");
            // SAFETY: NSPasteboardTypeString is an immutable AppKit constant.
            let string_type = unsafe { NSPasteboardTypeString };
            let types = NSArray::from_slice(&[string_type, &*concealed]);
            unsafe { board.declareTypes_owner(&types, None) };
            if !board.setString_forType(&NSString::from_str(text), string_type) {
                return Err("the clipboard refused the text".to_owned());
            }
            board.setString_forType(&NSString::from_str(""), &concealed);
            Ok(board.changeCount() as i64)
        })
    }

    fn clear_if_ours(&self, change: i64, ours: &str) {
        use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};

        objc2::rc::autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            // SAFETY: NSPasteboardTypeString is an immutable AppKit constant.
            let current = board.stringForType(unsafe { NSPasteboardTypeString });
            let still_ours = current.is_some_and(|text| text.to_string() == ours);
            if board.changeCount() as i64 == change || still_ours {
                board.clearContents();
            }
        });
    }
}

#[cfg(not(target_os = "macos"))]
impl Clipboard for SystemClipboard {
    fn write_concealed(&self, _text: &str) -> Result<i64, String> {
        Err("copying is only supported on macOS for now".to_owned())
    }

    fn clear_if_ours(&self, _change: i64, _ours: &str) {}
}

#[cfg(test)]
pub mod fake {
    use std::sync::Mutex;

    use super::Clipboard;

    /// An in-memory clipboard for tests.
    #[derive(Default)]
    pub struct FakeClipboard {
        pub inner: Mutex<(Option<String>, i64)>,
    }

    impl FakeClipboard {
        pub fn text(&self) -> Option<String> {
            self.inner.lock().unwrap().0.clone()
        }

        /// Another app copies `text`.
        pub fn copy_other(&self, text: &str) {
            let mut inner = self.inner.lock().unwrap();
            inner.0 = Some(text.to_owned());
            inner.1 += 1;
        }
    }

    impl Clipboard for FakeClipboard {
        fn write_concealed(&self, text: &str) -> Result<i64, String> {
            let mut inner = self.inner.lock().unwrap();
            inner.0 = Some(text.to_owned());
            inner.1 += 1;
            Ok(inner.1)
        }

        fn clear_if_ours(&self, change: i64, ours: &str) {
            let mut inner = self.inner.lock().unwrap();
            if inner.1 == change || inner.0.as_deref() == Some(ours) {
                inner.0 = None;
                inner.1 += 1;
            }
        }
    }
}
