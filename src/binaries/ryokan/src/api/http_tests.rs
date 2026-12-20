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

//! Http-tests of the endpoints of ryokan, which run without a stack.
//!
//! A fake miko verifies the tokens, another fake serves the parts of miko (endpoints, quota),
//! omamori (secrets) and onsen (volumes), which ryokan calls. The fake records the secrets and
//! volumes, so the tests check, that ryokan cleans up after a failure.

use std::collections::HashSet;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use actix_web::http::StatusCode;
use actix_web::{App, HttpResponse, HttpServer, web};
use chrono::Utc;
use serde_json::{Value, json};
use serial_test::serial;
use uuid::Uuid;

use ainari_api::auth_middleware::ApiValidationConfig;
use ainari_api::testing::FakeMiko;
use ainari_api_structs::storage_structs::{
    StorageBackendResp, StorageBackendType, VolumeConnection, VolumeCreateInternalReq,
    VolumeInfoResp, VolumeResizeInternalReq, VolumeState,
};
use ainari_common::config::{Api, MikoEndpoint};
use ainari_common::secret::Secret;

use super::http_server::create_server;
use crate::config;
use crate::database::host_table::{self, HostEntry};
use crate::database::volume_table;

/// State of the fake components, which the tests change and check
#[derive(Default)]
struct FakeState {
    /// Limits of the quota of the volumes
    max_volume: i32,
    max_volume_size: i32,
    /// The onsen fails to create a volume
    fail_volume_create: bool,
    /// Secrets, which exist in the omamori
    secrets: HashSet<Uuid>,
    /// Volumes, which exist in the onsen
    volumes: HashSet<Uuid>,
}

type Shared = web::Data<Arc<Mutex<FakeState>>>;

/// Ryokan on free local ports together with its fakes
struct TestRyokan {
    /// Address of the public api
    address: String,
    /// Valid token of a member of the project
    token: String,
    /// Project of the token
    project: String,
    state: Arc<Mutex<FakeState>>,
    /// Onsen-host of the fake onsen
    host_uuid: Uuid,
    _miko: FakeMiko,
}

impl Drop for TestRyokan {
    fn drop(&mut self) {
        config::set_miko_endpoint(None);
        let _ = host_table::remove_test_host(&self.host_uuid);
        let _ = volume_table::remove_volumes_of_project(&self.project);
    }
}

const API_KEY: &str = "local-internal-api-key";

/// Starts the fake components on a free local port.
///
/// # Returns
///
/// The address and the state of the fake.
fn start_fake_components() -> (String, Arc<Mutex<FakeState>>) {
    let state = Arc::new(Mutex::new(FakeState {
        max_volume: 10,
        max_volume_size: 100,
        ..Default::default()
    }));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let data = web::Data::new(state.clone());
    let own_address = web::Data::new(address.clone());
    let server = HttpServer::new(move || {
        App::new()
            .app_data(data.clone())
            .app_data(own_address.clone())
            .route("/v1alpha/endpoints", web::get().to(endpoints))
            .route("/v1alpha/quota", web::get().to(quota))
            .route(
                "/v1alpha/secret/generate/internal",
                web::post().to(new_secret),
            )
            .route("/v1alpha/secret/clone/internal", web::post().to(new_secret))
            .route(
                "/v1alpha/secret/{uuid}/internal",
                web::delete().to(delete_secret),
            )
            .route("/v1alpha/volume/internal", web::post().to(create_volume))
            .route(
                "/v1alpha/volume/{id}/internal",
                web::delete().to(delete_volume),
            )
            .route(
                "/v1alpha/volume/{id}/size/internal",
                web::put().to(resize_volume),
            )
            .route(
                "/v1alpha/volume/{id}/connection/internal",
                web::get().to(volume_connection),
            )
            .route("/v1alpha/backend/internal", web::get().to(backend))
    })
    .workers(1)
    .listen(listener)
    .unwrap()
    .run();
    actix_rt::spawn(server);
    (address, state)
}

/// Endpoints of miko, which only name the fake as omamori
async fn endpoints(address: web::Data<String>) -> HttpResponse {
    let field = json!({"public_address": "", "internal_address": address.as_str()});
    let empty = json!({"public_address": "", "internal_address": ""});
    HttpResponse::Ok().json(json!({
        "hanami": empty, "ryokan": empty, "torii": empty, "omamori": field,
    }))
}

/// Quota of the project of the token
async fn quota(state: Shared) -> HttpResponse {
    let state = state.lock().unwrap();
    HttpResponse::Ok().json(json!({
        "project_id": "project", "max_virtual_machine": 10, "max_image": 10, "max_secret": 100,
        "max_network": 10, "max_floating_ip": 10, "max_volume": state.max_volume,
        "max_volume_size": state.max_volume_size, "created_at": Utc::now(), "created_by": "admin",
        "updated_at": Utc::now(), "updated_by": "admin",
    }))
}

/// New or cloned secret of the omamori
async fn new_secret(state: Shared) -> HttpResponse {
    let uuid = Uuid::new_v4();
    state.lock().unwrap().secrets.insert(uuid);
    HttpResponse::Created().json(json!({
        "uuid": uuid, "name": "secret", "owned_by": "volume", "resource_uuid": null,
        "created_at": Utc::now(), "created_by": "user", "updated_at": Utc::now(),
        "updated_by": "user",
    }))
}

/// Deletes a secret of the omamori
async fn delete_secret(state: Shared, uuid: web::Path<Uuid>) -> HttpResponse {
    state.lock().unwrap().secrets.remove(&uuid);
    HttpResponse::NoContent().finish()
}

/// Information of a volume of the fake onsen
fn volume_info(backend_id: Uuid, size: u64) -> VolumeInfoResp {
    VolumeInfoResp {
        backend_id,
        state: VolumeState::Ready,
        size,
        used_size: 0,
    }
}

/// Creates a volume in the onsen, which fails, if the test requests it
async fn create_volume(state: Shared, body: web::Json<VolumeCreateInternalReq>) -> HttpResponse {
    let mut state = state.lock().unwrap();
    if state.fail_volume_create {
        return HttpResponse::InternalServerError().body("storage is broken");
    }
    state.volumes.insert(body.backend_id);
    HttpResponse::Created().json(volume_info(body.backend_id, body.size))
}

/// Deletes a volume of the onsen
async fn delete_volume(state: Shared, id: web::Path<Uuid>) -> HttpResponse {
    state.lock().unwrap().volumes.remove(&id);
    HttpResponse::NoContent().finish()
}

/// Grows a volume of the onsen
async fn resize_volume(
    id: web::Path<Uuid>,
    body: web::Json<VolumeResizeInternalReq>,
) -> HttpResponse {
    HttpResponse::Ok().json(volume_info(*id, body.size))
}

/// Connection of a volume of the onsen
async fn volume_connection(id: web::Path<Uuid>) -> HttpResponse {
    HttpResponse::Ok().json(VolumeConnection::Nfs {
        server: "10.0.0.5".to_string(),
        export: "/".to_string(),
        file_name: format!("{id}.img"),
    })
}

/// Storage-backend of the onsen
async fn backend() -> HttpResponse {
    HttpResponse::Ok().json(StorageBackendResp {
        backend_type: StorageBackendType::Local,
        supports_volumes: true,
        total_capacity: 1 << 40,
        free_capacity: 1 << 40,
    })
}

/// Starts ryokan with its fakes and registers the fake onsen as host with volumes.
async fn start_ryokan() -> TestRyokan {
    let (components, state) = start_fake_components();
    config::set_miko_endpoint(Some(MikoEndpoint {
        address: components.clone(),
    }));

    let public = TcpListener::bind("127.0.0.1:0").unwrap();
    let internal = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", public.local_addr().unwrap());
    let api = Api {
        public_ip: "127.0.0.1".to_string(),
        public_port: public.local_addr().unwrap().port(),
        internal_ip: "127.0.0.1".to_string(),
        internal_port: internal.local_addr().unwrap().port(),
    };
    let fake_miko = FakeMiko::start(API_KEY);
    let miko = MikoEndpoint {
        address: fake_miko.address.clone(),
    };
    let validation = ApiValidationConfig::new(&miko, &api, &Secret::from(API_KEY), true)
        .restrict_internal_endpoints(api.internal_port);
    validation.start_token_verifier();
    let project = format!("http-test-{}", Uuid::new_v4());
    let token = fake_miko.token("test-user", &project);
    for _ in 0..50 {
        if validation.token_verifier.verify(&token).is_ok() {
            break;
        }
        actix_rt::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    actix_rt::spawn(create_server(public, internal, validation).unwrap());

    let host_uuid = Uuid::new_v4();
    host_table::add_host(HostEntry {
        uuid: host_uuid,
        name: "http-test-onsen".to_string(),
        address: components,
        is_backup_target: false,
        backend_type: "LOCAL".to_string(),
        supports_volumes: true,
        created_at: Utc::now(),
        created_by: "admin".to_string(),
        updated_at: Utc::now(),
        updated_by: "admin".to_string(),
    })
    .unwrap();

    TestRyokan {
        address,
        token,
        project,
        state,
        host_uuid,
        _miko: fake_miko,
    }
}

impl TestRyokan {
    /// Sends a request to the public api of ryokan.
    ///
    /// # Returns
    ///
    /// The status and the json-body of the response, or `Null` for an empty body.
    async fn request(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let client = awc::Client::default();
        let url = format!("{}/v1alpha/{path}", self.address);
        let request = match method {
            "GET" => client.get(url),
            "POST" => client.post(url),
            "PUT" => client.put(url),
            "DELETE" => client.delete(url),
            _ => panic!("unknown method {method}"),
        }
        .bearer_auth(&self.token);
        let mut response = match body {
            Some(body) => request.send_json(&body).await,
            None => request.send().await,
        }
        .unwrap();
        let content = response.body().await.unwrap();
        let value = serde_json::from_slice(&content).unwrap_or(Value::Null);
        (response.status(), value)
    }

    /// Creates a volume and returns its UUID.
    async fn create_volume(&self, size: u64) -> Uuid {
        let (status, volume) = self
            .request(
                "POST",
                "volume",
                Some(json!({"name": "volume", "size": size})),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{volume}");
        assert_eq!(volume["volume_status"], "AVAILABLE");
        volume["uuid"].as_str().unwrap().parse().unwrap()
    }

    /// Number of secrets and volumes in the fakes of omamori and onsen
    fn stored(&self) -> (usize, usize) {
        let state = self.state.lock().unwrap();
        (state.secrets.len(), state.volumes.len())
    }
}

#[actix_rt::test]
#[serial]
async fn test_create_and_delete_volume() {
    let ryokan = start_ryokan().await;
    let volume_uuid = ryokan.create_volume(10).await;
    assert_eq!(ryokan.stored(), (1, 1));

    let (status, volume) = ryokan
        .request("GET", &format!("volume/{volume_uuid}"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(volume["size"], 10);
    let (_, list) = ryokan.request("GET", "volume", None).await;
    assert_eq!(list["volumes"].as_array().unwrap().len(), 1);

    // the deletion removes the volume and its secret from onsen and omamori
    let (status, _) = ryokan
        .request("DELETE", &format!("volume/{volume_uuid}"), None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(ryokan.stored(), (0, 0));
    let (status, _) = ryokan
        .request("GET", &format!("volume/{volume_uuid}"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[actix_rt::test]
#[serial]
async fn test_create_volume_over_quota() {
    let ryokan = start_ryokan().await;
    ryokan.state.lock().unwrap().max_volume_size = 15;
    ryokan.create_volume(10).await;

    // the size of all volumes is limited and the secret of the rejected volume is removed
    let (status, _) = ryokan
        .request("POST", "volume", Some(json!({"name": "volume", "size": 6})))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(ryokan.stored(), (1, 1));

    // the number of volumes is limited
    ryokan.state.lock().unwrap().max_volume = 1;
    let (status, _) = ryokan
        .request("POST", "volume", Some(json!({"name": "volume", "size": 1})))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(ryokan.stored(), (1, 1));
}

#[actix_rt::test]
#[serial]
async fn test_failed_create_is_cleaned_up() {
    let ryokan = start_ryokan().await;
    ryokan.state.lock().unwrap().fail_volume_create = true;

    let (status, _) = ryokan
        .request("POST", "volume", Some(json!({"name": "volume", "size": 1})))
        .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);

    // neither the entry nor the secret stays behind
    let (_, list) = ryokan.request("GET", "volume", None).await;
    assert!(list["volumes"].as_array().unwrap().is_empty());
    assert_eq!(ryokan.stored(), (0, 0));
}

#[actix_rt::test]
#[serial]
async fn test_resize_volume() {
    let ryokan = start_ryokan().await;
    let volume_uuid = ryokan.create_volume(10).await;
    let path = format!("volume/{volume_uuid}/size");
    let resize = |size: u64| ryokan.request("PUT", &path, Some(json!({"size": size})));

    let (status, volume) = resize(20).await;
    assert_eq!(status, StatusCode::OK, "{volume}");
    assert_eq!(volume["size"], 20);
    assert_eq!(volume["volume_status"], "AVAILABLE");

    // a volume never shrinks
    assert_eq!(resize(5).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(resize(20).await.0, StatusCode::BAD_REQUEST);
    // and grows only within the quota
    assert_eq!(resize(101).await.0, StatusCode::CONFLICT);
}

#[actix_rt::test]
#[serial]
async fn test_attached_volume_is_not_changed() {
    let ryokan = start_ryokan().await;
    let volume_uuid = ryokan.create_volume(10).await;
    volume_table::attach_for_test(&volume_uuid);

    let (status, _) = ryokan
        .request(
            "PUT",
            &format!("volume/{volume_uuid}/size"),
            Some(json!({"size": 20})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = ryokan
        .request("DELETE", &format!("volume/{volume_uuid}"), None)
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(ryokan.stored(), (1, 1));
}
