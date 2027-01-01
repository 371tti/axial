use std::{sync::mpsc, thread, time::Duration};

use ash::vk;

use super::{Renderer, Result};

type Status = std::result::Result<(), vk::Result>;

pub(super) struct Waiter {
    request: mpsc::Sender<()>,
    result: mpsc::Receiver<Status>,
    pending: bool,
}

impl Renderer {
    /// Install once before submitting. The notification carries no resources.
    pub fn notify_completion(&mut self, wake: impl Fn() + Send + 'static) -> Result<()> {
        assert!(
            self.waiter.is_none(),
            "GPU completion notifications already have a fence waiter"
        );
        assert!(
            self.in_flight.is_none(),
            "GPU completion notifications must be installed before submitting a frame"
        );
        let (request, work) = mpsc::channel();
        let (done, result) = mpsc::channel();
        let device = self.vulkan.device.clone();
        let fence = self.fence;
        thread::Builder::new()
            .name("axial-gpu".into())
            .spawn(move || {
                while let Ok(()) = work.recv() {
                    // Renderer cannot reset the fence while the submission is in flight.
                    // Drop waits for this call to return or retains the device and fence.
                    let status = unsafe { device.wait_for_fences(&[fence], true, u64::MAX) };
                    if done.send(status).is_err() {
                        break;
                    }
                    wake();
                }
            })?;
        self.waiter = Some(Waiter {
            request,
            result,
            pending: false,
        });
        Ok(())
    }

    pub(super) fn fence_ready(&mut self) -> Result<bool> {
        let Some(waiter) = &mut self.waiter else {
            // Standalone offscreen callers have no event loop.
            return Ok(unsafe { self.vulkan.device.get_fence_status(self.fence)? });
        };
        let status = match waiter.result.try_recv() {
            Ok(status) => status,
            Err(mpsc::TryRecvError::Empty) => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        waiter.pending = false;
        status?;
        Ok(true)
    }

    pub(super) fn wait_for_submission(&mut self) -> Status {
        if let Some(waiter) = &self.waiter
            && waiter.pending
        {
            return waiter
                .result
                .recv_timeout(Duration::from_secs(2))
                .unwrap_or(Err(vk::Result::TIMEOUT));
        }
        unsafe {
            self.vulkan
                .device
                .wait_for_fences(&[self.fence], true, 2_000_000_000)
        }
    }
}

impl Waiter {
    pub(super) fn arm(&mut self) -> Result<()> {
        self.request.send(())?;
        self.pending = true;
        Ok(())
    }
}
