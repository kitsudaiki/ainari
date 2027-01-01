// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use std::process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::runtime::Builder;
use tokio::task::LocalSet;

use super::job_queue::JobQueue;
use super::jobs::{Job, process_job};
use ainari_common::sync::MutexExt;

/// Thread, which processes the jobs of its own queue one after another.
pub struct WorkerThread {
    pub queue: Arc<Mutex<JobQueue>>,
    pub handle: Option<JoinHandle<()>>,
    pub running: Arc<AtomicBool>,
}

impl WorkerThread {
    /// Creates a new WorkerThread.
    ///
    /// The thread is started right away and processes jobs from its own queue until it is
    /// stopped again, which happens when the `WorkerThread` is dropped.
    ///
    /// # Returns
    /// * `WorkerThread` - A new WorkerThread
    pub fn new() -> Self {
        log::info!("Create Worker-Thread.");

        let running = Arc::new(AtomicBool::new(true));
        let running_clone = Arc::clone(&running);

        let queue = Arc::new(Mutex::new(JobQueue::default()));
        let queue_clone = Arc::clone(&queue);

        let handle = thread::spawn(move || {
            log::info!("Started Worker-Thread.");

            // Build a single-threaded Tokio runtime specifically for this OS thread, because the
            // clients of the other components are not `Send`
            let rt = match Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    // without its runtime the worker-thread can not process anything, so its
                    // tasks would be lost silently
                    log::error!("Failed to build tokio runtime of the worker-thread: {e}");
                    process::exit(1);
                }
            };
            let local = LocalSet::new();

            local.block_on(&rt, async move {
                while running_clone.load(Ordering::Relaxed) {
                    let next_job = queue_clone.lock_or_recover().get();
                    match next_job {
                        Some(job) => process_job(job).await,
                        // Sleep briefly if there are no jobs to process
                        None => tokio::time::sleep(Duration::from_millis(100)).await,
                    }
                }

                log::info!("Stopped Worker-Thread.");
            });
        });

        WorkerThread {
            queue,
            handle: Some(handle),
            running,
        }
    }

    /// Stops the worker thread.
    ///
    /// This function sets the running flag to false and waits for the thread to finish execution.
    pub fn stop(&mut self) {
        self.running.store(false, Ordering::Relaxed);

        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    /// Adds a job to the thread's job queue.
    ///
    /// # Arguments
    ///
    /// * `job` - The job to be added to the queue
    pub fn add_job(&mut self, job: Job) {
        self.queue.lock_or_recover().add(job);
    }
}

impl Drop for WorkerThread {
    /// Ensures the worker thread is stopped when the WorkerThread is dropped.
    fn drop(&mut self) {
        self.stop();
    }
}
