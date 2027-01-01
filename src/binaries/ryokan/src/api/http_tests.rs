// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

//! Http-tests of the endpoints of ryokan, which run without a stack.
//!
//! A fake miko verifies the tokens, another fake serves the parts of miko (endpoints, quota),
//! omamori (secrets) and onsen (volumes and files of the object store), which ryokan calls. The
//! fake records the secrets, volumes and files, so the tests check, that ryokan cleans up after a
//! failure.

use std::collections::{HashMap, HashSet};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use actix_web::http::StatusCode;
use actix_web::http::header::CONTENT_TYPE;
use actix_web::{App, HttpResponse, HttpServer, web};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::TimeDelta;
use chrono::Utc;
use serde_json::{Value, json};
use serial_test::serial;
use uuid::Uuid;

use ainari_api::auth_middleware::ApiValidationConfig;
use ainari_api::testing::FakeMiko;
use ainari_api_structs::storage_structs::{
    ObjectFilesDeleteReq, StorageBackendResp, StorageBackendType, VolumeConnection,
    VolumeCreateInternalReq, VolumeInfoResp, VolumeResizeInternalReq, VolumeState,
};
use ainari_common::config::{Api, MikoEndpoint};
use ainari_common::secret::Secret;

use super::http_server::create_server;
use crate::config;
use crate::database::host_table::{self, HostEntry};
use crate::database::object_table::{self, ObjectLimits, ObjectUploadEntry};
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
    /// Limits of the quota of the object store
    max_object: i32,
    max_object_size: i32,
    /// The onsen fails to store a file of the object store
    fail_object_upload: bool,
    /// The onsen fails to delete files of the object store
    fail_object_delete: bool,
    /// Files of the object store, which exist in the onsen
    objects: HashMap<Uuid, Vec<u8>>,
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
        config::set_public_file_key(None);
        let _ = host_table::remove_test_host(&self.host_uuid);
        let _ = volume_table::remove_volumes_of_project(&self.project);
        object_table::remove_object_store_of_project(&self.project);
    }
}

const API_KEY: &str = "local-internal-api-key";

/// Public address of ryokan, which the fake miko returns
const PUBLIC_ADDRESS: &str = "http://ryokan.public";

/// Starts the fake components on a free local port.
///
/// # Returns
///
/// The address and the state of the fake.
fn start_fake_components() -> (String, Arc<Mutex<FakeState>>) {
    let state = Arc::new(Mutex::new(FakeState {
        max_volume: 10,
        max_volume_size: 100,
        max_object: 100,
        max_object_size: 1,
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
                "/v1alpha/secret/{uuid}/payload",
                web::get().to(secret_payload),
            )
            .route(
                "/v1alpha/object/delete/internal",
                web::post().to(delete_object_files),
            )
            .route(
                "/v1alpha/object/{uuid}/internal",
                web::put().to(upload_object_file),
            )
            .route(
                "/v1alpha/object/{uuid}/internal",
                web::get().to(download_object_file),
            )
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
    let ryokan = json!({"public_address": PUBLIC_ADDRESS, "internal_address": ""});
    HttpResponse::Ok().json(json!({
        "hanami": empty, "ryokan": ryokan, "torii": empty, "omamori": field,
    }))
}

/// Quota of the project of the token
async fn quota(state: Shared) -> HttpResponse {
    let state = state.lock().unwrap();
    HttpResponse::Ok().json(json!({
        "project_id": "project", "max_virtual_machine": 10, "max_image": 10, "max_secret": 100,
        "max_network": 10, "max_floating_ip": 10, "max_volume": state.max_volume,
        "max_volume_size": state.max_volume_size, "max_object": state.max_object,
        "max_object_size": state.max_object_size,
        "created_at": Utc::now(), "created_by": "admin", "updated_at": Utc::now(), "updated_by": "admin",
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

/// Payload of a secret of the omamori, which is a valid key derived from its UUID
async fn secret_payload(state: Shared, uuid: web::Path<Uuid>) -> HttpResponse {
    if !state.lock().unwrap().secrets.contains(&uuid) {
        return HttpResponse::NotFound().finish();
    }
    let key = [uuid.as_bytes().as_slice(), uuid.as_bytes().as_slice()].concat();
    HttpResponse::Ok().json(json!({"secret_payload": STANDARD.encode(key)}))
}

/// Stores a file of the object store in the onsen, which fails, if the test requests it
async fn upload_object_file(
    state: Shared,
    uuid: web::Path<Uuid>,
    body: web::Bytes,
) -> HttpResponse {
    let mut state = state.lock().unwrap();
    if state.fail_object_upload {
        return HttpResponse::InternalServerError().body("storage is broken");
    }
    state.objects.insert(*uuid, body.to_vec());
    HttpResponse::NoContent().finish()
}

/// Sends a file of the object store of the onsen
async fn download_object_file(state: Shared, uuid: web::Path<Uuid>) -> HttpResponse {
    match state.lock().unwrap().objects.get(&uuid) {
        Some(content) => HttpResponse::Ok().body(content.clone()),
        None => HttpResponse::NotFound().finish(),
    }
}

/// Deletes files of the object store of the onsen
async fn delete_object_files(state: Shared, body: web::Json<ObjectFilesDeleteReq>) -> HttpResponse {
    let mut state = state.lock().unwrap();
    if state.fail_object_delete {
        return HttpResponse::InternalServerError().body("storage is broken");
    }
    for uuid in &body.file_uuids {
        state.objects.remove(uuid);
    }
    HttpResponse::NoContent().finish()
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

    /// Uploads a file into the object store.
    ///
    /// # Returns
    ///
    /// The status and the json-body of the response
    async fn upload(&self, path: &str, content: &[u8], overwrite: bool) -> (StatusCode, Value) {
        self.upload_with_type(path, content, overwrite, "text/plain")
            .await
    }

    /// Uploads a file with the given content-type into the object store.
    ///
    /// # Returns
    ///
    /// The status and the json-body of the response
    async fn upload_with_type(
        &self,
        path: &str,
        content: &[u8],
        overwrite: bool,
        content_type: &str,
    ) -> (StatusCode, Value) {
        let boundary = "http-test-boundary";
        let mut body = Vec::new();
        for (name, value) in [("path", path), ("overwrite", &overwrite.to_string())] {
            body.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n\
                     {value}\r\n"
                )
                .as_bytes(),
            );
        }
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; \
                 filename=\"file\"\r\nContent-Type: {content_type}\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(content);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let mut response = awc::Client::default()
            .post(format!("{}/v1alpha/object/file", self.address))
            .bearer_auth(&self.token)
            .insert_header((
                CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .send_body(body)
            .await
            .unwrap();
        let content = response.body().await.unwrap();
        let value = serde_json::from_slice(&content).unwrap_or(Value::Null);
        (response.status(), value)
    }

    /// Downloads a file of the object store.
    ///
    /// # Returns
    ///
    /// The status, the header `Content-Disposition` and the content of the response
    async fn download(&self, path: &str) -> (StatusCode, String, Vec<u8>) {
        let mut response = awc::Client::default()
            .get(format!("{}/v1alpha/object/file", self.address))
            .query(&[("path", path)])
            .unwrap()
            .bearer_auth(&self.token)
            .send()
            .await
            .unwrap();
        let disposition = response
            .headers()
            .get("Content-Disposition")
            .map(|value| value.to_str().unwrap().to_string())
            .unwrap_or_default();
        let content = response.body().limit(1 << 20).await.unwrap().to_vec();
        (response.status(), disposition, content)
    }

    /// Returns a file or directory of the object store.
    async fn get_object(&self, path: &str) -> (StatusCode, Value) {
        let query = serde_urlencoded::to_string([("path", path)]).unwrap();
        self.request("GET", &format!("object?{query}"), None).await
    }

    /// Names of the entries of a directory of the object store
    async fn entry_names(&self, path: &str) -> Vec<String> {
        let (status, directory) = self.get_object(path).await;
        assert_eq!(status, StatusCode::OK, "{directory}");
        directory["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["name"].as_str().unwrap().to_string())
            .collect()
    }

    /// Moves a file or directory of the object store.
    async fn move_object(&self, source: &str, target: &str) -> (StatusCode, Value) {
        self.request(
            "POST",
            "object/move",
            Some(json!({"source_path": source, "target_path": target})),
        )
        .await
    }

    /// Deletes a file or directory of the object store.
    async fn delete_object(&self, path: &str, recursive: bool) -> StatusCode {
        let query = serde_urlencoded::to_string([
            ("path", path.to_string()),
            ("recursive", recursive.to_string()),
        ])
        .unwrap();
        self.request("DELETE", &format!("object?{query}"), None)
            .await
            .0
    }

    /// Enables or disables the public access of a file or directory.
    async fn set_public(&self, path: &str, is_public: bool) -> (StatusCode, Value) {
        self.request(
            "PUT",
            "object/public",
            Some(json!({"path": path, "is_public": is_public})),
        )
        .await
    }

    /// Reads a public address without token.
    ///
    /// # Returns
    ///
    /// The status, the headers and the content of the response
    async fn public_get(
        &self,
        url: &str,
        accept: &str,
    ) -> (StatusCode, awc::http::header::HeaderMap, Vec<u8>) {
        // the public address of the fake miko is replaced by the real address of ryokan
        let url = url.replace(PUBLIC_ADDRESS, &self.address);
        let mut response = awc::Client::default()
            .get(url)
            .insert_header(("Accept", accept))
            .send()
            .await
            .unwrap();
        let headers = response.headers().clone();
        let content = response.body().limit(1 << 20).await.unwrap().to_vec();
        (response.status(), headers, content)
    }

    /// Public address of an entry
    fn public_url(&self, path: &str) -> String {
        format!("{PUBLIC_ADDRESS}/v1alpha/public/{}{path}", self.project)
    }

    /// Key-type and file-UUID of a file in the database
    fn stored_key(&self, path: &str) -> (String, Uuid) {
        let context = ainari_api_structs::user_context::UserContext {
            token: String::new(),
            user_id: "test-user".to_string(),
            project_id: self.project.clone(),
            is_admin: false.to_string(),
            project_role: ainari_common::enums::ProjectRole::Member.to_string(),
        };
        let segments = crate::core::object_path::parse_path(path).unwrap();
        let entry = object_table::get_object_by_path(&segments, &context)
            .unwrap()
            .unwrap();
        (entry.key_type, entry.file_uuid)
    }

    /// Number of objects of the usage of the object store
    async fn number_of_objects(&self) -> u64 {
        let (status, usage) = self.request("GET", "object/usage", None).await;
        assert_eq!(status, StatusCode::OK, "{usage}");
        usage["number_of_objects"].as_u64().unwrap()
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

#[actix_rt::test]
#[serial]
async fn test_upload_and_download_object() {
    let ryokan = start_ryokan().await;
    let content: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();

    let (status, file) = ryokan.upload("/docs/report.txt", &content, false).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    assert_eq!(file["path"], "/docs/report.txt");
    assert_eq!(file["file_size"], content.len());
    assert_eq!(file["content_type"], "text/plain");
    assert_eq!(file["is_directory"], false);

    // the missing parent was created and the entries are listed directories first
    ryokan.upload("/docs/a.txt", b"a", false).await;
    ryokan
        .request("POST", "object/directory", Some(json!({"path": "/docs/z"})))
        .await;
    assert_eq!(ryokan.entry_names("/").await, ["docs"]);
    assert_eq!(
        ryokan.entry_names("/docs").await,
        ["z", "a.txt", "report.txt"]
    );
    let (status, _) = ryokan.get_object("/docs/missing").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // the file is stored encrypted and all files share the one secret of the project
    {
        let state = ryokan.state.lock().unwrap();
        assert_eq!(state.objects.len(), 2);
        assert!(
            state
                .objects
                .values()
                .all(|stored| stored.as_slice() != content.as_slice())
        );
        assert_eq!(state.secrets.len(), 1);
    }

    let (status, disposition, downloaded) = ryokan.download("/docs/report.txt").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(downloaded, content);
    assert_eq!(disposition, "attachment; filename*=UTF-8\'\'report.txt");
    let (status, _, _) = ryokan.download("/docs").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    assert_eq!(ryokan.number_of_objects().await, 4);
}

#[actix_rt::test]
#[serial]
async fn test_upload_conflicts() {
    let ryokan = start_ryokan().await;
    ryokan.upload("/dir/file", b"old", false).await;

    // an existing file is only replaced with overwrite, which deletes the old content
    let (status, _) = ryokan.upload("/dir/file", b"new", false).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, replaced) = ryokan.upload("/dir/file", b"new", true).await;
    assert_eq!(status, StatusCode::CREATED, "{replaced}");
    assert_eq!(ryokan.download("/dir/file").await.2, b"new");
    assert_eq!(ryokan.state.lock().unwrap().objects.len(), 1);

    // a directory is never replaced by a file and a file is no directory
    for path in ["/dir", "/dir/file/sub"] {
        let (status, _) = ryokan.upload(path, b"x", true).await;
        assert_eq!(status, StatusCode::CONFLICT, "{path}");
    }
    let (status, _) = ryokan
        .request(
            "POST",
            "object/directory",
            Some(json!({"path": "/dir/file/sub"})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // invalid paths
    for path in ["dir/file", "/", "/dir/../file"] {
        let (status, _) = ryokan.upload(path, b"x", false).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
    }

    // nothing of the rejected uploads stays behind
    assert_eq!(ryokan.state.lock().unwrap().objects.len(), 1);
    assert_eq!(ryokan.number_of_objects().await, 2);
}

#[actix_rt::test]
#[serial]
async fn test_create_object_directory() {
    let ryokan = start_ryokan().await;
    let create =
        |path: &str| ryokan.request("POST", "object/directory", Some(json!({"path": path})));

    let (status, directory) = create("/a/b/c").await;
    assert_eq!(status, StatusCode::CREATED, "{directory}");
    assert_eq!(directory["path"], "/a/b/c");
    assert_eq!(directory["is_directory"], true);
    // an existing directory is no error
    assert_eq!(create("/a/b").await.0, StatusCode::CREATED);
    assert_eq!(ryokan.number_of_objects().await, 3);
    assert_eq!(create("/a/./b").await.0, StatusCode::BAD_REQUEST);
}

#[actix_rt::test]
#[serial]
async fn test_upload_over_quota() {
    let ryokan = start_ryokan().await;
    ryokan.state.lock().unwrap().max_object = 2;

    assert_eq!(
        ryokan.upload("/dir/first", b"1", false).await.0,
        StatusCode::CREATED
    );
    // the file itself and its new parent-directory don't fit anymore
    assert_eq!(
        ryokan.upload("/second", b"2", false).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        ryokan.upload("/other/second", b"2", false).await.0,
        StatusCode::CONFLICT
    );
    let (status, _) = ryokan
        .request("POST", "object/directory", Some(json!({"path": "/new"})))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // the size of all files is limited as well
    {
        let mut state = ryokan.state.lock().unwrap();
        state.max_object = 100;
        state.max_object_size = 0;
    }
    assert_eq!(
        ryokan.upload("/dir/big", b"2", false).await.0,
        StatusCode::CONFLICT
    );

    assert_eq!(ryokan.number_of_objects().await, 2);
    assert_eq!(ryokan.state.lock().unwrap().objects.len(), 1);
}

#[actix_rt::test]
#[serial]
async fn test_failed_upload_is_cleaned_up() {
    let ryokan = start_ryokan().await;
    ryokan.state.lock().unwrap().fail_object_upload = true;

    let (status, _) = ryokan.upload("/dir/file", b"content", false).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);

    // neither the file nor its upload stays behind
    assert!(ryokan.entry_names("/").await.is_empty());
    assert_eq!(ryokan.number_of_objects().await, 0);
    assert!(ryokan.state.lock().unwrap().objects.is_empty());
}

#[actix_rt::test]
#[serial]
async fn test_stale_uploads_are_removed() {
    let ryokan = start_ryokan().await;
    let limits = ObjectLimits {
        max_object: 100,
        max_bytes: 1 << 30,
    };
    let context = ainari_api_structs::user_context::UserContext {
        token: String::new(),
        user_id: "test-user".to_string(),
        project_id: ryokan.project.clone(),
        is_admin: false.to_string(),
        project_role: ainari_common::enums::ProjectRole::Member.to_string(),
    };

    // an upload, which broke off a day ago, and one, which still runs
    let hosts = host_table::list_hosts(&context).unwrap();
    let onsen_address = &hosts
        .iter()
        .find(|h| h.uuid == ryokan.host_uuid)
        .unwrap()
        .address;
    let stale = Uuid::new_v4();
    let running = Uuid::new_v4();
    for (uuid, age) in [(stale, TimeDelta::hours(25)), (running, TimeDelta::zero())] {
        let upload = ObjectUploadEntry {
            uuid,
            project_id: ryokan.project.clone(),
            file_size: 10,
            onsen_address: onsen_address.clone(),
            created_at: chrono::Utc::now() - age,
        };
        assert!(object_table::add_upload(upload, &limits, &context).is_ok());
        ryokan
            .state
            .lock()
            .unwrap()
            .objects
            .insert(uuid, vec![0; 10]);
    }
    assert_eq!(ryokan.number_of_objects().await, 2);

    // the next upload of the project removes the upload, which broke off, with its file
    assert_eq!(
        ryokan.upload("/file", b"x", false).await.0,
        StatusCode::CREATED
    );
    assert_eq!(ryokan.number_of_objects().await, 2);
    let state = ryokan.state.lock().unwrap();
    assert!(!state.objects.contains_key(&stale));
    assert!(state.objects.contains_key(&running));
}

#[actix_rt::test]
#[serial]
async fn test_move_object() {
    let ryokan = start_ryokan().await;
    ryokan.upload("/a/b/file", b"content", false).await;
    ryokan.upload("/other/x", b"x", false).await;

    // move and rename together, the content moves with a directory
    let (status, moved) = ryokan.move_object("/a/b", "/other/renamed").await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["path"], "/other/renamed");
    assert_eq!(moved["entries"][0]["path"], "/other/renamed/file");
    assert_eq!(ryokan.download("/other/renamed/file").await.2, b"content");
    assert!(ryokan.entry_names("/a").await.is_empty());

    // rename in place
    assert_eq!(
        ryokan.move_object("/other/x", "/other/y").await.0,
        StatusCode::OK
    );
    assert_eq!(ryokan.entry_names("/other").await, ["renamed", "y"]);

    for (source, target, expected) in [
        ("/other", "/other/renamed/other", StatusCode::CONFLICT),
        ("/other/y", "/other/renamed", StatusCode::CONFLICT),
        ("/other", "/other/y/other", StatusCode::CONFLICT),
        ("/missing", "/x", StatusCode::NOT_FOUND),
        ("/other", "/missing/other", StatusCode::NOT_FOUND),
        ("/", "/x", StatusCode::BAD_REQUEST),
        ("/other", "/", StatusCode::BAD_REQUEST),
    ] {
        assert_eq!(
            ryokan.move_object(source, target).await.0,
            expected,
            "{source} -> {target}"
        );
    }

    // a move never touches the files on the onsen
    assert_eq!(ryokan.state.lock().unwrap().objects.len(), 2);
}

#[actix_rt::test]
#[serial]
async fn test_delete_object() {
    let ryokan = start_ryokan().await;
    ryokan.upload("/dir/sub/first", b"1", false).await;
    ryokan.upload("/dir/second", b"2", false).await;
    ryokan.upload("/keep", b"3", false).await;
    assert_eq!(ryokan.stored().0, 1);

    // a directory with content is only deleted recursively
    assert_eq!(
        ryokan.delete_object("/dir", false).await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        ryokan.delete_object("/dir/second", false).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ryokan.delete_object("/dir", true).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(ryokan.entry_names("/").await, ["keep"]);
    assert_eq!(ryokan.state.lock().unwrap().objects.len(), 1);

    assert_eq!(
        ryokan.delete_object("/dir", true).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ryokan.delete_object("/", true).await,
        StatusCode::BAD_REQUEST
    );

    // an empty directory needs no recursive
    ryokan
        .request("POST", "object/directory", Some(json!({"path": "/empty"})))
        .await;
    assert_eq!(
        ryokan.delete_object("/empty", false).await,
        StatusCode::NO_CONTENT
    );

    // with the last file the secret of the project is deleted, so the project can be deleted
    assert_eq!(
        ryokan.delete_object("/keep", false).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(ryokan.number_of_objects().await, 0);
    assert_eq!(ryokan.stored().0, 0);
    assert!(ryokan.state.lock().unwrap().objects.is_empty());
}

#[actix_rt::test]
#[serial]
async fn test_failed_delete_can_be_repeated() {
    let ryokan = start_ryokan().await;
    ryokan.upload("/dir/file", b"1", false).await;
    ryokan.state.lock().unwrap().fail_object_delete = true;

    // nothing is deleted, if the onsen fails
    assert_eq!(
        ryokan.delete_object("/dir", true).await,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(ryokan.number_of_objects().await, 2);
    assert_eq!(ryokan.stored().0, 1);

    ryokan.state.lock().unwrap().fail_object_delete = false;
    assert_eq!(
        ryokan.delete_object("/dir", true).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(ryokan.number_of_objects().await, 0);
    assert_eq!(ryokan.stored().0, 0);
}

#[actix_rt::test]
#[serial]
async fn test_failed_first_upload_removes_the_secret() {
    let ryokan = start_ryokan().await;
    ryokan.state.lock().unwrap().fail_object_upload = true;

    // the secret of the project was created for the upload, but is not used by any file
    assert_eq!(
        ryokan.upload("/file", b"1", false).await.0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(ryokan.stored().0, 0);
}

#[actix_rt::test]
#[serial]
async fn test_public_file() {
    let ryokan = start_ryokan().await;
    ryokan.upload("/docs/a.txt", b"hello", false).await;
    let (_, private_file_uuid) = ryokan.stored_key("/docs/a.txt");
    let url = ryokan.public_url("/docs/a.txt");

    // a private file is not found without token
    assert_eq!(
        ryokan.public_get(&url, "*/*").await.0,
        StatusCode::NOT_FOUND
    );

    let (status, file) = ryokan.set_public("/docs/a.txt", true).await;
    assert_eq!(status, StatusCode::OK, "{file}");
    assert_eq!(file["is_public"], true);
    assert_eq!(file["public_url"], url);

    // the file was re-encrypted with the public key into a new file on the onsen, the secret of
    // the project isn't used anymore
    let (key_type, public_file_uuid) = ryokan.stored_key("/docs/a.txt");
    assert_eq!(key_type, "PUBLIC");
    {
        let state = ryokan.state.lock().unwrap();
        assert_eq!(state.objects.len(), 1);
        assert!(state.objects.contains_key(&public_file_uuid));
        assert!(!state.objects.contains_key(&private_file_uuid));
        assert!(state.secrets.is_empty());
    }

    let (status, headers, content) = ryokan.public_get(&url, "*/*").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(content, b"hello");
    assert_eq!(headers.get("X-Content-Type-Options").unwrap(), "nosniff");
    assert_eq!(headers.get("Content-Security-Policy").unwrap(), "sandbox");
    assert!(
        headers
            .get("Content-Disposition")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("inline")
    );
    // the directory itself is not public
    let directory_url = ryokan.public_url("/docs");
    assert_eq!(
        ryokan.public_get(&directory_url, "*/*").await.0,
        StatusCode::NOT_FOUND
    );

    // revoked files are re-encrypted with the secret of the project again
    let (status, file) = ryokan.set_public("/docs/a.txt", false).await;
    assert_eq!(status, StatusCode::OK, "{file}");
    assert!(file["public_url"].is_null());
    assert_eq!(ryokan.stored_key("/docs/a.txt").0, "PROJECT");
    assert_eq!(
        ryokan.public_get(&url, "*/*").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(ryokan.stored().0, 1);
    assert_eq!(ryokan.download("/docs/a.txt").await.2, b"hello");
    assert_eq!(ryokan.state.lock().unwrap().objects.len(), 1);
}

#[actix_rt::test]
#[serial]
async fn test_public_directory() {
    let ryokan = start_ryokan().await;
    ryokan
        .upload_with_type("/pub/page.html", b"<script></script>", false, "text/html")
        .await;
    ryokan
        .upload("/pub/sub/a b%+\u{fc}.txt", b"nested", false)
        .await;
    ryokan.upload("/private/file", b"secret", false).await;

    let (status, directory) = ryokan.set_public("/pub", true).await;
    assert_eq!(status, StatusCode::OK, "{directory}");
    assert_eq!(ryokan.stored_key("/pub/page.html").0, "PUBLIC");
    assert_eq!(ryokan.stored_key("/pub/sub/a b%+\u{fc}.txt").0, "PUBLIC");
    assert_eq!(ryokan.stored_key("/private/file").0, "PROJECT");

    // the entries inherit the public access of their directory
    let (_, sub) = ryokan.get_object("/pub/sub").await;
    assert_eq!(sub["is_public"], false);
    let nested_url = sub["entries"][0]["public_url"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        nested_url,
        ryokan.public_url("/pub/sub/a%20b%25%2B%C3%BC.txt")
    );
    assert_eq!(ryokan.public_get(&nested_url, "*/*").await.2, b"nested");

    // the listing as json and as html-page
    let (status, _, content) = ryokan.public_get(&ryokan.public_url("/pub"), "*/*").await;
    assert_eq!(status, StatusCode::OK);
    let listing: Value = serde_json::from_slice(&content).unwrap();
    assert_eq!(listing["path"], "/pub");
    assert_eq!(listing["entries"][0]["name"], "sub");
    assert_eq!(listing["entries"][1]["name"], "page.html");
    assert!(listing["entries"][0].get("uuid").is_none());
    let (status, headers, content) = ryokan
        .public_get(&ryokan.public_url("/pub"), "text/html,*/*")
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers
            .get("Content-Type")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    let page = String::from_utf8(content).unwrap();
    assert!(page.contains(&format!("href=\"{}\"", ryokan.public_url("/pub/page.html"))));

    // active content is only sent as attachment
    let (_, headers, _) = ryokan
        .public_get(&ryokan.public_url("/pub/page.html"), "*/*")
        .await;
    assert!(
        headers
            .get("Content-Disposition")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("attachment")
    );

    // a new file in a public directory is encrypted with the public key directly
    ryokan.upload("/pub/new", b"new", false).await;
    assert_eq!(ryokan.stored_key("/pub/new").0, "PUBLIC");
    assert_eq!(
        ryokan
            .public_get(&ryokan.public_url("/pub/new"), "*/*")
            .await
            .2,
        b"new"
    );

    // private, missing and invalid paths and the root are not found
    for path in [
        "/private/file",
        "/private",
        "/pub/missing",
        "/",
        "/pub/..",
        "/pub//new",
    ] {
        assert_eq!(
            ryokan.public_get(&ryokan.public_url(path), "*/*").await.0,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    let other_project = format!("{PUBLIC_ADDRESS}/v1alpha/public/other/pub/new");
    assert_eq!(
        ryokan.public_get(&other_project, "*/*").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ryokan.set_public("/", true).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        ryokan.set_public("/missing", true).await.0,
        StatusCode::NOT_FOUND
    );
}

#[actix_rt::test]
#[serial]
async fn test_move_changes_encryption() {
    let ryokan = start_ryokan().await;
    ryokan.upload("/private/file", b"content", false).await;
    ryokan
        .request("POST", "object/directory", Some(json!({"path": "/pub"})))
        .await;
    ryokan.set_public("/pub", true).await;

    // into a public directory
    let (status, moved) = ryokan.move_object("/private/file", "/pub/file").await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["public_url"], ryokan.public_url("/pub/file"));
    assert_eq!(ryokan.stored_key("/pub/file").0, "PUBLIC");
    let url = ryokan.public_url("/pub/file");
    assert_eq!(ryokan.public_get(&url, "*/*").await.2, b"content");

    // and out of it again
    ryokan.move_object("/pub/file", "/private/file").await;
    assert_eq!(ryokan.stored_key("/private/file").0, "PROJECT");
    assert_eq!(
        ryokan.public_get(&url, "*/*").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(ryokan.download("/private/file").await.2, b"content");
    assert_eq!(ryokan.state.lock().unwrap().objects.len(), 1);
}

#[actix_rt::test]
#[serial]
async fn test_failed_reencryption_can_be_repeated() {
    let ryokan = start_ryokan().await;
    ryokan.upload("/file", b"content", false).await;
    let before = ryokan.stored_key("/file");
    ryokan.state.lock().unwrap().fail_object_upload = true;

    // the file stays unchanged and is not served, until it is re-encrypted
    assert_eq!(
        ryokan.set_public("/file", true).await.0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(ryokan.stored_key("/file"), before);
    let url = ryokan.public_url("/file");
    assert_eq!(
        ryokan.public_get(&url, "*/*").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(ryokan.state.lock().unwrap().objects.len(), 1);
    assert_eq!(ryokan.number_of_objects().await, 1);

    // the repeated request re-encrypts the file
    ryokan.state.lock().unwrap().fail_object_upload = false;
    assert_eq!(ryokan.set_public("/file", true).await.0, StatusCode::OK);
    assert_eq!(ryokan.stored_key("/file").0, "PUBLIC");
    assert_eq!(ryokan.public_get(&url, "*/*").await.2, b"content");
}

#[actix_rt::test]
#[serial]
async fn test_public_access_disabled_without_key() {
    let ryokan = start_ryokan().await;
    ryokan.upload("/pub/file", b"content", false).await;
    ryokan.set_public("/pub", true).await;
    let url = ryokan.public_url("/pub/file");
    assert_eq!(ryokan.public_get(&url, "*/*").await.0, StatusCode::OK);

    // without the key of the config nothing is public anymore and nothing can become public
    config::set_public_file_key(Some(None));
    assert_eq!(
        ryokan.public_get(&url, "*/*").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ryokan.set_public("/pub/file", true).await.0,
        StatusCode::CONFLICT
    );
}
