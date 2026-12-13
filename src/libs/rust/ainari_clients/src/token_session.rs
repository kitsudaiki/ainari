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

//! Job-session of a component, which acts for a user longer than the lifetime of the
//! access-tokens, like a migration, a backup or a task, which waits in a queue.

use std::time::{Duration, Instant};

use crate::{handle_response, prepare_client};
use ainari_api_structs::auth_structs::{JobSessionReq, TokenRevokeReq, UserTokenResp};
use ainari_api_structs::user_context::UserContext;
use ainari_common::error::AinariError;
use ainari_common::secret::Secret;
use awc::http::StatusCode;

/// Share of the lifetime of an access-token, after which it is refreshed. The rest is the
/// margin for the requests, which are sent with the token, before it is refreshed again.
const REFRESH_AFTER_SHARE: u32 = 2;

/// Job-session at miko, whose access-token is refreshed, as long as the job runs.
///
/// The session is independent of the session of the user, so it is not ended by a logout of the
/// user. It ends with `end`, at its maximal lifetime, or with the deletion of its user or project.
/// The refresh-token is only kept in memory, because the jobs aren't continued after a restart.
pub struct TokenSession {
    /// Address of miko, which has to reach its internal endpoints
    miko_address: String,
    /// Skip the verification of the certificate of miko
    insecure: bool,
    /// Context with the current access-token
    context: UserContext,
    /// Current refresh-token, which is replaced with every refresh
    refresh_token: Secret,
    /// Point in time, when the current access-token was created
    refreshed_at: Instant,
    /// Lifetime of the current access-token
    lifetime: Duration,
    /// True, after the session was ended
    ended: bool,
}

impl TokenSession {
    /// Starts a new job-session for the user of a context.
    ///
    /// # Arguments
    ///
    /// * `miko_address` - Address of miko, which has to reach its internal endpoints
    /// * `internal_api_key` - The internal API-key
    /// * `context` - Context of the request, which starts the job, with a valid token
    /// * `project_id` - Project of the job, or None for the project of the context
    /// * `description` - Description of the job, like the component and the ID of the job
    /// * `insecure` - Skip the verification of the certificate of miko
    ///
    /// # Returns
    ///
    /// The session, or the error of miko, like `Unauthorized`, if the token is not valid anymore.
    pub async fn start(
        miko_address: &str,
        internal_api_key: &Secret,
        context: &UserContext,
        project_id: Option<&str>,
        description: &str,
        insecure: bool,
    ) -> Result<Self, AinariError> {
        let client = prepare_client(miko_address, insecure);
        let url = format!("{miko_address}/v1alpha/token/job/internal");
        let body = JobSessionReq {
            project_id: project_id.map(str::to_string),
            description: description.to_string(),
        };

        let response = client
            .post(url)
            .insert_header(("Authorization", format!("Bearer {}", context.token)))
            .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
            .send_json(&body)
            .await;
        let tokens: UserTokenResp = handle_response(response, "job-session", "").await?;

        let mut session = TokenSession {
            miko_address: miko_address.to_string(),
            insecure,
            context: context.clone(),
            refresh_token: Secret::from(""),
            refreshed_at: Instant::now(),
            lifetime: Duration::ZERO,
            ended: false,
        };
        session.apply(tokens, Instant::now())?;
        log::debug!(
            "Started job-session of user '{}' in project '{}': {description}",
            session.context.user_id,
            session.context.project_id
        );
        Ok(session)
    }

    /// Returns the context without refreshing its token.
    ///
    /// Only for assigning errors to the user, because the token may be expired.
    ///
    /// # Returns
    ///
    /// The context of the user of the session.
    pub fn user_context(&self) -> &UserContext {
        &self.context
    }

    /// Returns the context with an access-token, which is valid for at least half of its
    /// lifetime.
    ///
    /// # Returns
    ///
    /// The context with a valid token, or the error of miko, if the token had to be refreshed and
    /// miko refused it, like at the end of the maximal lifetime of the session.
    pub async fn context(&mut self) -> Result<&UserContext, AinariError> {
        if self.refreshed_at.elapsed() >= self.lifetime / REFRESH_AFTER_SHARE {
            self.refresh().await?;
        }
        Ok(&self.context)
    }

    /// Replaces the access-token by a new one.
    ///
    /// This is done by `context` before the token expires, and has to be called once by the
    /// caller, if a request was rejected with `401`, because a changed role of the user makes the
    /// token outdated before it expires. Miko reads the role again with the refresh.
    ///
    /// # Returns
    ///
    /// Ok, if the token was refreshed, or the error of miko.
    pub async fn refresh(&mut self) -> Result<(), AinariError> {
        if self.ended {
            return Err(AinariError::Unauthorized(
                "The job-session was already ended".to_string(),
            ));
        }

        let started_at = Instant::now();
        let client = prepare_client(&self.miko_address, self.insecure);
        let url = format!("{}/v1alpha/token", self.miko_address);
        let form = [
            ("grant_type", "refresh_token"),
            ("token_format", "jwt"),
            ("refresh_token", self.refresh_token.reveal()),
        ];

        let response = client.post(url).send_form(&form).await;
        let tokens: UserTokenResp = handle_response(response, "job-session", "").await?;
        self.apply(tokens, started_at)?;
        log::debug!(
            "Refreshed token of job-session of user '{}', valid for {}s",
            self.context.user_id,
            self.lifetime.as_secs()
        );
        Ok(())
    }

    /// Ends the session, so its tokens are rejected and it can't be refreshed anymore. It has to
    /// be called at the end of the job, also if the job failed.
    ///
    /// # Returns
    ///
    /// Ok, if the session was ended, also if it was already ended before.
    pub async fn end(&mut self) -> Result<(), AinariError> {
        if self.ended {
            return Ok(());
        }

        let client = prepare_client(&self.miko_address, self.insecure);
        let url = format!("{}/v1alpha/token", self.miko_address);
        let body = TokenRevokeReq {
            refresh_token: self.refresh_token.reveal().to_string(),
        };

        let response = client.delete(url).send_json(&body).await;
        match response {
            Ok(resp) if resp.status() == StatusCode::NO_CONTENT => {
                self.ended = true;
                log::debug!("Ended job-session of user '{}'", self.context.user_id);
                Ok(())
            }
            Ok(resp) => Err(AinariError::internal(format!(
                "Failed to end job-session, got response-code: {}",
                resp.status()
            ))),
            Err(e) => Err(AinariError::internal(format!(
                "Failed to end job-session: {e}"
            ))),
        }
    }

    /// Takes over new tokens of miko.
    ///
    /// # Arguments
    ///
    /// * `tokens` - The response of miko with the new tokens
    /// * `requested_at` - Point in time, when the tokens were requested
    ///
    /// # Returns
    ///
    /// Ok, if the tokens were taken over, or an error, if the response is incomplete.
    fn apply(&mut self, tokens: UserTokenResp, requested_at: Instant) -> Result<(), AinariError> {
        let refresh_token = tokens.refresh_token.ok_or_else(|| {
            AinariError::internal("Miko returned no refresh-token for the job-session")
        })?;
        self.context =
            UserContext::from_token(&tokens.access_token).map_err(AinariError::internal)?;
        self.refresh_token = Secret::from(refresh_token);
        self.refreshed_at = requested_at;
        self.lifetime = Duration::from_secs(tokens.expires);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{App, HttpRequest, HttpResponse, HttpServer, web};
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use std::collections::HashMap;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const API_KEY: &str = "test-key";
    const USER_TOKEN: &str = "user-token";

    /// State of the fake miko.
    #[derive(Default)]
    struct FakeState {
        /// Number of the last issued token-pair
        issued: u32,
        /// Number of refreshes
        refreshes: u32,
        /// Lifetime of the access-tokens in seconds
        lifetime: u64,
        /// The session was ended
        ended: bool,
    }

    /// Unsigned token with the context of the user, which is enough for the session.
    fn token(number: u32, project_id: &str) -> String {
        let payload = serde_json::json!({
            "user_id": "user",
            "project_id": project_id,
            "is_admin": "false",
            "project_role": "member",
            "jti": number.to_string(),
        });
        format!("e30.{}.sig", URL_SAFE_NO_PAD.encode(payload.to_string()))
    }

    /// Issues a new token-pair of the session.
    fn issue(state: &mut FakeState, project_id: &str) -> HttpResponse {
        state.issued += 1;
        HttpResponse::Ok().json(UserTokenResp {
            access_token: token(state.issued, project_id),
            token_type: "bearer".to_string(),
            expires: state.lifetime,
            refresh_token: Some(format!("refresh-{}", state.issued)),
            session_expires: Some(3600),
        })
    }

    async fn start_job(
        req: HttpRequest,
        body: web::Json<JobSessionReq>,
        state: web::Data<Mutex<FakeState>>,
    ) -> HttpResponse {
        let header = |name| req.headers().get(name).and_then(|v| v.to_str().ok());
        if header("X-Internal-API-Key") != Some(API_KEY)
            || header("Authorization") != Some(&format!("Bearer {USER_TOKEN}"))
        {
            return HttpResponse::Unauthorized().finish();
        }
        let project_id = body.project_id.clone().unwrap_or("project".to_string());
        issue(&mut state.lock().unwrap(), &project_id)
    }

    async fn refresh(
        form: web::Form<HashMap<String, String>>,
        state: web::Data<Mutex<FakeState>>,
    ) -> HttpResponse {
        let mut state = state.lock().unwrap();
        let current = format!("refresh-{}", state.issued);
        if state.ended || form.get("refresh_token") != Some(&current) {
            return HttpResponse::Unauthorized().finish();
        }
        state.refreshes += 1;
        issue(&mut state, "project")
    }

    async fn end(
        body: web::Json<TokenRevokeReq>,
        state: web::Data<Mutex<FakeState>>,
    ) -> HttpResponse {
        let mut state = state.lock().unwrap();
        if body.refresh_token != format!("refresh-{}", state.issued) {
            return HttpResponse::Unauthorized().finish();
        }
        state.ended = true;
        HttpResponse::NoContent().finish()
    }

    /// Starts a fake miko, which issues access-tokens with the given lifetime.
    fn start_miko(lifetime: u64) -> (String, Arc<web::Data<Mutex<FakeState>>>) {
        let state = web::Data::new(Mutex::new(FakeState {
            lifetime,
            ..Default::default()
        }));
        let served = state.clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = HttpServer::new(move || {
            App::new()
                .app_data(served.clone())
                .route("/v1alpha/token/job/internal", web::post().to(start_job))
                .route("/v1alpha/token", web::post().to(refresh))
                .route("/v1alpha/token", web::delete().to(end))
        })
        .workers(1)
        .listen(listener)
        .unwrap()
        .run();
        actix_rt::spawn(server);
        (address, Arc::new(state))
    }

    fn user_context() -> UserContext {
        UserContext {
            token: USER_TOKEN.to_string(),
            user_id: "user".to_string(),
            project_id: "project".to_string(),
            is_admin: false.to_string(),
            project_role: "member".to_string(),
        }
    }

    async fn start(address: &str, project_id: Option<&str>) -> Result<TokenSession, AinariError> {
        TokenSession::start(
            address,
            &Secret::from(API_KEY),
            &user_context(),
            project_id,
            "test job",
            false,
        )
        .await
    }

    #[actix_rt::test]
    async fn test_token_session() {
        let (address, state) = start_miko(2);

        // the session gets its own token
        let mut session = start(&address, None).await.unwrap();
        assert_eq!(session.user_context().token, token(1, "project"));

        // the token is not refreshed before half of its lifetime
        assert_eq!(session.context().await.unwrap().token, token(1, "project"));
        assert_eq!(state.lock().unwrap().refreshes, 0);

        // but afterwards
        actix_rt::time::sleep(Duration::from_millis(1100)).await;
        let refreshed = session.context().await.unwrap().token.clone();
        assert_ne!(refreshed, token(1, "project"));
        assert_eq!(state.lock().unwrap().refreshes, 1);
        assert_eq!(session.context().await.unwrap().token, refreshed);

        // the caller refreshes the token after a 401
        session.refresh().await.unwrap();
        assert_eq!(state.lock().unwrap().refreshes, 2);
        assert_ne!(session.user_context().token, refreshed);

        // the end of the session, which can't be used anymore afterwards
        session.end().await.unwrap();
        assert!(state.lock().unwrap().ended);
        assert!(session.end().await.is_ok());
        assert!(matches!(
            session.refresh().await,
            Err(AinariError::Unauthorized(_))
        ));
    }

    #[actix_rt::test]
    async fn test_token_session_errors() {
        let (address, state) = start_miko(60);

        // miko refuses a session for an invalid token
        let invalid = UserContext {
            token: "invalid".to_string(),
            ..user_context()
        };
        let result = TokenSession::start(
            &address,
            &Secret::from(API_KEY),
            &invalid,
            None,
            "test job",
            false,
        )
        .await;
        assert!(matches!(result, Err(AinariError::Unauthorized(_))));

        // a session for another project gets the context of this project
        let other = start(&address, Some("other-project")).await.unwrap();
        assert_eq!(other.user_context().project_id, "other-project");

        // a session, which was ended by miko, can't be refreshed anymore
        let mut session = start(&address, None).await.unwrap();
        state.lock().unwrap().ended = true;
        assert!(matches!(
            session.refresh().await,
            Err(AinariError::Unauthorized(_))
        ));
    }
}
