// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use std::collections::VecDeque;

use super::jobs::Job;

/// Queue of the jobs of one worker-thread.
#[derive(Default, Debug)]
pub struct JobQueue {
    pub queue: VecDeque<Job>,
}

impl JobQueue {
    /// Adds a new job to the end of the queue.
    ///
    /// # Arguments
    ///
    /// * `job` - The job, which is processed after all jobs, which are already queued
    pub fn add(&mut self, job: Job) {
        log::debug!("added job {} to job-queue", job.uuid);
        self.queue.push_back(job);
    }

    /// Removes and returns the job at the front of the queue.
    ///
    /// # Returns
    ///
    /// The next job, or `None`, if the queue is empty.
    pub fn get(&mut self) -> Option<Job> {
        self.queue.pop_front()
    }

    /// Returns the number of jobs, which wait in the queue.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.queue.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::backup::{BackupJob, BackupScope};
    use crate::core::processing::jobs::JobVariant;
    use ainari_api_structs::user_context::UserContext;
    use ainari_common::secret::Secret;
    use uuid::Uuid;

    fn new_job() -> Job {
        Job {
            uuid: Uuid::new_v4(),
            backup_uuid: Uuid::new_v4(),
            project_id: "test-project".to_string(),
            context: UserContext {
                token: String::new(),
                user_id: "test-user".to_string(),
                project_id: "test-project".to_string(),
                is_admin: false.to_string(),
                project_role: "member".to_string(),
            },
            credentials: crate::core::services::Credentials::Request(String::new()),
            lock_effective_at: std::time::Instant::now(),
            variant: JobVariant::Backup(BackupJob {
                scope: BackupScope::Project,
                passphrase: Secret::from("passphrase"),
                stop_vms: false,
                include_images: false,
                include_objects: false,
            }),
        }
    }

    #[test]
    fn test_add_and_get() {
        let mut queue = JobQueue::default();
        let (job1, job2) = (new_job(), new_job());
        let (uuid1, uuid2) = (job1.uuid, job2.uuid);

        queue.add(job1);
        queue.add(job2);
        assert_eq!(queue.len(), 2);

        assert_eq!(queue.get().unwrap().uuid, uuid1);
        assert_eq!(queue.get().unwrap().uuid, uuid2);
        assert!(queue.get().is_none());
    }
}
