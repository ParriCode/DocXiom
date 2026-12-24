//! Run an operation periodically until it fails or the user stops it.

use std::{
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::Duration,
};

/// Call `cycle` now and again after each pause, until `stop` receives a message.
///
/// The pause starts when a cycle ends, so cycles never overlap. A stop request
/// received during a cycle takes effect when it finishes. Dropping the sender
/// also stops the loop.
///
/// # Errors
/// Returns the first failure without retrying, because each attempt may cost tokens.
///
/// ```
/// use std::{sync::mpsc, time::Duration};
///
/// let (sender, stop) = mpsc::channel();
/// let mut cycles = 0;
/// docxiom::workflow::repeat(Duration::from_millis(1), &stop, || {
///     cycles += 1;
///     if cycles == 3 {
///         sender.send(()).unwrap();
///     }
///     Ok::<_, ()>(())
/// })
/// .unwrap();
/// assert_eq!(cycles, 3);
/// ```
pub fn repeat<E>(
    pause: Duration,
    stop: &Receiver<()>,
    mut cycle: impl FnMut() -> Result<(), E>,
) -> Result<(), E> {
    loop {
        cycle()?;
        if stop.recv_timeout(pause) != Err(RecvTimeoutError::Timeout) {
            return Ok(());
        }
    }
}
