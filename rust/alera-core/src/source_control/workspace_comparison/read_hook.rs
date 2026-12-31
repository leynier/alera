//! Lets a test act between the look at the checkout and the read of a file.

use std::{cell::RefCell, path::Path};

type Hook = Box<dyn FnMut(&Path)>;

thread_local! {
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
}

pub(in crate::source_control) fn set(hook: impl FnMut(&Path) + 'static) {
    HOOK.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
}

pub(in crate::source_control) fn clear() {
    HOOK.with(|slot| *slot.borrow_mut() = None);
}

pub(super) fn run(path: &Path) {
    HOOK.with(|slot| {
        if let Some(hook) = slot.borrow_mut().as_mut() {
            hook(path);
        }
    });
}
