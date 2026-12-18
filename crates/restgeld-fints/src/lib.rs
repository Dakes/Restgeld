//! Fetching bank statements over `FinTS`, the German online banking protocol, for restgeld.
//!
//! Free of GPUI and of the store: it speaks to the bank and hands back raw statements and plain
//! results. It talks only to the `FinTS` server of a bank from the directory, and only reads.

use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

mod adapter;
mod bank;
pub mod check;
#[cfg(feature = "debug-log")]
pub mod debug;

#[cfg(all(feature = "debug-log", not(debug_assertions)))]
compile_error!(
    "the feature `debug-log` is for development builds only: a release build never carries the \
     detailed error log (AGENTS.md, FinTS)"
);
pub mod directory;
pub mod flicker;
mod product_number;
mod transport;
mod wire;

pub use adapter::{connect, session_methods, session_with_method};
pub use bank::{
    Access, Approval, Balance, Bank, BankAccount, BankError, Ended, Fetched, Format, Method, Outcome, Period, Picture,
    Pin, Step, WrongTan,
};
pub use product_number::ProductNumber;

/// The log target of the `FinTS` library, whose records can hold the bank's texts and account
/// data. The app's logger drops everything under it (design D11).
pub const LIBRARY_LOG_TARGET: &str = "fints_client";

/// Runs a future of the `FinTS` library to its end on this thread. The library waits for
/// nothing but the transport, and ours blocks, so the future is ready at its first poll
/// (design D5).
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::yield_now();
    }
}

#[cfg(test)]
mod tests {
    use super::block_on;

    #[test]
    fn block_on_completes_with_blocking_transport() {
        async fn step(value: u32) -> u32 {
            std::future::ready(value + 1).await
        }
        assert_eq!(block_on(async { step(step(1).await).await }), 3);
    }
}
