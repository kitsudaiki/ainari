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

//! Job-session of a task, so a task doesn't depend on the token of the request, which created it,
//! while it waits in the queue or runs longer than the token.

use futures::lock::Mutex;

use ainari_api_structs::user_context::UserContext;
use ainari_clients::token_session::TokenSession;
use ainari_common::error::AinariError;

use crate::config;

/// Job-session of a task, or none for the tasks, which don't call other components.
///
/// The session is behind a mutex, because the handlers only get a shared reference to the task,
/// but the refresh of the token changes the session.
#[derive(Default)]
pub struct TaskSession(Option<Mutex<TokenSession>>);

impl std::fmt::Debug for TaskSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TaskSession({})", self.0.is_some())
    }
}

impl TaskSession {
    /// Starts a job-session for the user of a context.
    ///
    /// The token of the context can also belong to the job-session of another component, like
    /// the one of a backup of isekai or a migration of hanami.
    ///
    /// # Arguments
    ///
    /// * `context` - Context of the request, which creates the task
    /// * `description` - Description of the task
    ///
    /// # Returns
    ///
    /// The session, or the error of miko, like `Unauthorized`, if the token is not valid anymore.
    pub async fn start(context: &UserContext, description: &str) -> Result<Self, AinariError> {
        let session = TokenSession::start(
            &config::CONFIG.miko.address,
            &config::INTERNAL_API_KEY,
            context,
            None,
            description,
            config::CONFIG.skip_tls_verification,
        )
        .await?;
        Ok(TaskSession(Some(Mutex::new(session))))
    }

    /// Returns a valid token for the calls to the other components, which is refreshed, if
    /// needed. Without a job-session, the token of the context is returned.
    ///
    /// # Arguments
    ///
    /// * `context` - Context of the task
    ///
    /// # Returns
    ///
    /// The token, or the error of miko, if the job-session couldn't be refreshed.
    pub async fn token(&self, context: &UserContext) -> Result<String, AinariError> {
        match &self.0 {
            None => Ok(context.token.clone()),
            Some(session) => Ok(session.lock().await.context().await?.token.clone()),
        }
    }

    /// Ends the job-session at the end of the task, so its tokens are rejected. Errors are only
    /// logged, because the session ends at its maximal lifetime anyway.
    pub async fn end(&self) {
        if let Some(session) = &self.0
            && let Err(e) = session.lock().await.end().await
        {
            log::warn!("Failed to end the job-session of a task: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[actix_rt::test]
    async fn test_without_session() {
        // without a job-session, the token of the context is used, and ending it does nothing
        let session = TaskSession::default();
        let context = UserContext {
            token: "token-of-the-request".to_string(),
            user_id: "user".to_string(),
            project_id: "project".to_string(),
            is_admin: false.to_string(),
            project_role: "member".to_string(),
        };
        assert_eq!(
            session.token(&context).await.ok().as_deref(),
            Some("token-of-the-request")
        );
        session.end().await;
    }
}
