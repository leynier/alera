//! Tests let another program write at fixed points of a stash operation. Outside
//! of tests nothing happens there.

/// Points of a move or a pop at which other programs can write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum During {
    Saved,
    Compared,
    Swapped,
    Indexed,
    PuttingBack,
    Placed,
    Applied,
}

#[cfg(not(test))]
pub(crate) fn reached(_: During) {}

#[cfg(test)]
pub(crate) fn reached(point: During) {
    let hook = OTHER_PROGRAM.take();
    if let Some(hook) = &hook {
        hook(point);
    }
    OTHER_PROGRAM.set(hook);
}

#[cfg(test)]
type OtherProgram = Box<dyn Fn(During)>;

#[cfg(test)]
thread_local! {
    /// What a test does at each of these points, on the thread of the move.
    pub(crate) static OTHER_PROGRAM: std::cell::Cell<Option<OtherProgram>> =
        const { std::cell::Cell::new(None) };
}
