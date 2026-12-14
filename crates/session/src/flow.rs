use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::Notify;

/// Tracks bytes sent to the UI but not yet acknowledged as rendered.
///
/// Above `high_water` the output pump pauses until the count drops to `low_water` (hysteresis
/// avoids rapid pause/resume flapping). While paused, the pump stops draining its input queue,
/// which stops the PTY/SSH reader, so the producer is throttled at the source.
pub struct FlowControl {
    unacked: AtomicUsize,
    high_water: usize,
    low_water: usize,
    notify: Notify,
}

impl FlowControl {
    pub fn new(high_water: usize, low_water: usize) -> Self {
        assert!(
            low_water <= high_water,
            "low_water must not exceed high_water"
        );
        Self {
            unacked: AtomicUsize::new(0),
            high_water,
            low_water,
            notify: Notify::new(),
        }
    }

    pub fn unacked(&self) -> usize {
        self.unacked.load(Ordering::Acquire)
    }

    pub(crate) fn add(&self, n: usize) {
        self.unacked.fetch_add(n, Ordering::AcqRel);
    }

    pub fn ack(&self, n: usize) {
        let mut current = self.unacked();
        let remaining = loop {
            let next = current.saturating_sub(n);
            match self.unacked.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break next,
                Err(actual) => current = actual,
            }
        };
        if remaining <= self.low_water {
            self.notify.notify_waiters();
        }
    }

    /// Drop all outstanding debt, e.g. when the UI side is gone and will never ack again.
    pub fn release(&self) {
        self.unacked.store(0, Ordering::Release);
        self.notify.notify_waiters();
    }

    pub(crate) async fn wait_for_capacity(&self) {
        if self.unacked() <= self.high_water {
            return;
        }
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            // Register before re-checking so an ack between the check and the await isn't lost.
            notified.as_mut().enable();
            if self.unacked() <= self.low_water {
                return;
            }
            notified.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test]
    async fn passes_through_below_high_water() {
        let flow = FlowControl::new(100, 50);
        flow.add(100);
        tokio::time::timeout(Duration::from_millis(10), flow.wait_for_capacity())
            .await
            .expect("should not block at exactly high water");
    }

    #[tokio::test]
    async fn blocks_until_drained_to_low_water() {
        let flow = Arc::new(FlowControl::new(100, 50));
        flow.add(150);
        let waiter = tokio::spawn({
            let flow = flow.clone();
            async move { flow.wait_for_capacity().await }
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        flow.ack(60); // 90 left: below high, but still above low -> keep waiting
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(!waiter.is_finished());
        flow.ack(40); // 50 left: resume
        tokio::time::timeout(Duration::from_millis(100), waiter)
            .await
            .expect("waiter should resume")
            .unwrap();
    }

    #[test]
    fn ack_saturates_at_zero() {
        let flow = FlowControl::new(10, 5);
        flow.add(3);
        flow.ack(100);
        assert_eq!(flow.unacked(), 0);
    }
}
