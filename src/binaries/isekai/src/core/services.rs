// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use futures::lock::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

use ainari_api_structs::task_structs::{TaskResp, TaskState};
use ainari_api_structs::user_context::UserContext;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::project::{lock_project, unlock_project};
use ainari_clients::task::get_task;
use ainari_clients::token_session::TokenSession;
use ainari_common::config::{Endpoint, Endpoints};
use ainari_common::error::AinariError;
use ainari_common::secret::Secret;

use crate::config;

/// Time between two requests of the state of a task of sakura
const TASK_POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Maximum time, which a task of sakura may take, like the saving of a large root-disk
const TASK_TIMEOUT: Duration = Duration::from_secs(12 * 60 * 60);

/// Token, with which the calls to the other components are done.
#[derive(Clone)]
pub enum Credentials {
    /// Token of a request, which is only used during the request
    Request(String),
    /// Job-session of a backup or restore, whose token is refreshed, as long as the job runs. It
    /// is independent of the session of the user, so a logout doesn't stop the job.
    Session(Arc<Mutex<TokenSession>>),
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Credentials::Request(_) => write!(f, "Credentials::Request"),
            Credentials::Session(_) => write!(f, "Credentials::Session"),
        }
    }
}

impl Credentials {
    /// Starts a job-session for a backup or restore.
    ///
    /// # Arguments
    ///
    /// * `context` - Context of the request, which starts the job
    /// * `project_id` - Project of the job. Only admins can use another project than the one of
    ///   the context, which is checked by miko.
    /// * `description` - Description of the job
    ///
    /// # Returns
    ///
    /// The credentials of the job, or the error of miko.
    pub async fn start_session(
        context: &UserContext,
        project_id: &str,
        description: &str,
    ) -> Result<Self, AinariError> {
        let session = TokenSession::start(
            &config::CONFIG.miko.internal_address,
            &config::INTERNAL_API_KEY,
            context,
            Some(project_id),
            description,
            config::CONFIG.skip_tls_verification,
        )
        .await?;
        Ok(Credentials::Session(Arc::new(Mutex::new(session))))
    }

    /// Returns a valid token, which is refreshed for a job-session, if needed.
    ///
    /// # Returns
    ///
    /// The token, or the error of miko, if the job-session couldn't be refreshed.
    pub async fn token(&self) -> Result<String, AinariError> {
        match self {
            Credentials::Request(token) => Ok(token.clone()),
            Credentials::Session(session) => {
                let mut session = session.lock().await;
                Ok(session.context().await?.token.clone())
            }
        }
    }

    /// Returns the context of the user, whose token is used, without refreshing it.
    ///
    /// # Returns
    ///
    /// The context of the job-session, or None for the token of a request.
    pub async fn session_context(&self) -> Option<UserContext> {
        match self {
            Credentials::Request(_) => None,
            Credentials::Session(session) => Some(session.lock().await.user_context().clone()),
        }
    }

    /// Ends a job-session at the end of its job, so its tokens are rejected. Errors are only
    /// logged, because the session ends at its maximal lifetime anyway.
    pub async fn end(&self) {
        if let Credentials::Session(session) = self
            && let Err(e) = session.lock().await.end().await
        {
            log::warn!("Failed to end the job-session: {e}");
        }
    }
}

/// Connection to the other components, which isekai orchestrates.
///
/// All calls are done with the token of the user, who has started the backup or restore, or of
/// the job-session of the backup or restore, and with the internal API-key, so they are not
/// blocked by the lock of the project.
pub struct Services {
    /// Endpoints of the components, like miko provides them
    pub endpoints: Endpoints,
    /// Endpoint of miko with its internal address
    pub miko: Endpoint,
    /// Token of the user or of the job
    credentials: Credentials,
}

impl Services {
    /// Requests the endpoints of the components from miko, for the calls of a request.
    ///
    /// # Arguments
    ///
    /// * `context` - Context of the user, whose token is used for all calls
    ///
    /// # Returns
    ///
    /// The connection to the components.
    pub async fn connect(context: &UserContext) -> Result<Self, AinariError> {
        Self::connect_with(Credentials::Request(context.token.clone())).await
    }

    /// Requests the endpoints of the components from miko.
    ///
    /// # Arguments
    ///
    /// * `credentials` - Token of the request or job-session of the job, which is used for all
    ///   calls
    ///
    /// # Returns
    ///
    /// The connection to the components.
    pub async fn connect_with(credentials: Credentials) -> Result<Self, AinariError> {
        let endpoints = get_endpoints(
            &config::CONFIG.miko.public(),
            config::CONFIG.skip_tls_verification,
        )
        .await?;
        Ok(Services {
            endpoints,
            miko: config::CONFIG.miko.endpoint(),
            credentials,
        })
    }

    /// Returns a valid token for the calls to the other components.
    ///
    /// # Returns
    ///
    /// The token, or the error of miko, if the job-session couldn't be refreshed.
    pub async fn token(&self) -> Result<String, AinariError> {
        self.credentials.token().await
    }

    /// Internal API-key of the deployment.
    pub fn key(&self) -> &Secret {
        &config::INTERNAL_API_KEY
    }

    /// True, if the certificates of the other components are not checked.
    pub fn insecure(&self) -> bool {
        config::CONFIG.skip_tls_verification
    }

    /// Locks a project for a job, so its users can only read it.
    ///
    /// The other components get the lock with the revocation-state of miko, so it applies to all
    /// of them only after `effective_after` seconds. Writes of users, which were accepted just
    /// before, can still change the project until then, so the job must not read the project
    /// before the returned time.
    ///
    /// # Arguments
    ///
    /// * `project_id` - The project
    /// * `job_uuid` - The job, which is the only one, which can remove the lock again
    /// * `reason` - Description of the job for the users
    ///
    /// # Returns
    ///
    /// The time, from which the lock applies to all components, if the project was locked, or
    /// `Conflict`, if it is already locked.
    pub async fn lock(
        &self,
        project_id: &str,
        job_uuid: &Uuid,
        reason: &str,
    ) -> Result<Instant, AinariError> {
        lock_project(
            &self.miko,
            &self.token().await?,
            self.key(),
            project_id,
            job_uuid,
            reason,
            self.insecure(),
        )
        .await
        .map(|resp| Instant::now() + Duration::from_secs(resp.effective_after))
    }

    /// Removes the lock of a project, which was set by a job.
    ///
    /// # Arguments
    ///
    /// * `project_id` - The project
    /// * `job_uuid` - The job, which has locked the project
    ///
    /// # Returns
    ///
    /// Ok, if the project is unlocked.
    pub async fn unlock(&self, project_id: &str, job_uuid: &Uuid) -> Result<(), AinariError> {
        unlock_project(
            &self.miko,
            &self.token().await?,
            self.key(),
            project_id,
            job_uuid,
            self.insecure(),
        )
        .await
        .map(|_| ())
    }

    /// Waits, until a task of sakura has ended.
    ///
    /// # Arguments
    ///
    /// * `sakura_address` - Internal address of the sakura-host, which processes the task
    /// * `task` - The task
    ///
    /// # Returns
    ///
    /// Ok, if the task was finished successfully, or an error with the messages of the task.
    pub async fn wait_for_task(
        &self,
        sakura_address: &str,
        task: &TaskResp,
    ) -> Result<(), AinariError> {
        let start = std::time::Instant::now();
        loop {
            let current = get_task(
                sakura_address,
                &self.token().await?,
                &task.uuid,
                self.insecure(),
            )
            .await?;
            match current.state {
                TaskState::Finished => return Ok(()),
                TaskState::Error | TaskState::Aborted => {
                    return Err(AinariError::internal(format!(
                        "Task '{}' ({}) failed: {}",
                        task.uuid,
                        task.description,
                        current.messages.join("; ")
                    )));
                }
                TaskState::Created | TaskState::Queued | TaskState::Active => {}
            }
            if start.elapsed() > TASK_TIMEOUT {
                return Err(AinariError::internal(format!(
                    "Task '{}' ({}) didn't end in time",
                    task.uuid, task.description
                )));
            }
            tokio::time::sleep(TASK_POLL_INTERVAL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[actix_rt::test]
    async fn test_request_credentials() {
        // the token of a request is used as it is, and ending it does nothing
        let credentials = Credentials::Request("token-of-the-request".to_string());
        assert_eq!(
            credentials.token().await.ok().as_deref(),
            Some("token-of-the-request")
        );
        assert!(credentials.session_context().await.is_none());
        credentials.end().await;
    }
}
