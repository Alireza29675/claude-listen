//! Writes the URL to the clipboard, marked so clipboard-history apps skip it.
//!
//! `org.nspasteboard.ConcealedType` is the shared convention (nspasteboard.org)
//! that Raycast, Maccy, Paste and others honour for passwords.

use std::sync::Arc;

pub trait Clipboard: Send + Sync {
    /// Writes `text` and returns the clipboard's change count after the write.
    fn write_concealed(&self, text: &str) -> Result<i64, String>;

    /// Clears the clipboard, but only if nothing else was copied since `change`.
    fn clear_if_unchanged(&self, change: i64);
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

    fn clear_if_unchanged(&self, change: i64) {
        use objc2_app_kit::NSPasteboard;

        objc2::rc::autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            if board.changeCount() as i64 == change {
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

    fn clear_if_unchanged(&self, _change: i64) {}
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

        /// Something else gets copied.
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

        fn clear_if_unchanged(&self, change: i64) {
            let mut inner = self.inner.lock().unwrap();
            if inner.1 == change {
                inner.0 = None;
                inner.1 += 1;
            }
        }
    }
}
