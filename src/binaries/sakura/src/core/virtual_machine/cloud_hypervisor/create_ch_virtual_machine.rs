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

use std::fs;
use std::io::{Seek, SeekFrom};
use std::net::Ipv4Addr;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use cloud_hypervisor_client::apis::DefaultApi;
use cloud_hypervisor_client::models::{
    ConsoleConfig, ConsoleMode, CpusConfig, DiskConfig, ImageType, MemoryConfig, NetConfig,
    PayloadConfig, SerialConfig, VmConfig,
};
use cloud_hypervisor_client::{SocketBasedApiClient, socket_based_api_client};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use ainari_api::error_mapping::*;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::virtual_machine_structs::DiskType;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::image::*;
use ainari_clients::public_key::get_public_key;
use ainari_clients::secret::get_secret_payload;
use ainari_clients::storage;
use ainari_clients::volume_attachment::{attach_volume, confirm_volume_attached};
use ainari_common::config::Endpoints;
use ainari_common::error::AinariError;
use ainari_common::functions::create_directory;
use ainari_files::file_encryption::decrypt_file;

use crate::config;
use crate::core::processing::task_session::TaskSession;
use crate::core::volume::{self, OpenedVolume};
use crate::database::virtual_machine_table;
use crate::database::virtual_machine_table::{VirtualMachineEntry, VirtualMachineState};
use crate::hanami_interaction::host_uuid;

/// Handle of a running cloud-hypervisor virtual_machine
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VmHandle {
    /// Name of the TAP-device, which is attached to the virtual_machine
    pub tap_name: String,
    /// Path of the API-socket of the cloud-hypervisor process
    pub socket_path: String,
    /// Process-id of the cloud-hypervisor process
    pub pid: u32,
}

/// Creates and boots a new cloud-hypervisor virtual_machine based on its database-entry
///
/// This downloads and converts the boot-image, creates the cloud-init seed-image, starts a new
/// cloud-hypervisor process and creates and boots the virtual_machine via its API-socket. The
/// virtual_machine is marked as running afterwards, or as error, if the creation failed, because
/// it can not be started in this case.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine to create
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(VmHandle)` with the handle of the running virtual_machine on success
/// * `Err(AinariError)` with an appropriate error on failure
pub async fn create_ch_virtual_machine(
    uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<VmHandle, AinariError> {
    let result = create_and_boot_vm(uuid, context, session).await;
    super::mark_error_on_failure(uuid, context, result)
}

/// Prepares all files of the virtual_machine and boots it in a new cloud-hypervisor process
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine to create
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(VmHandle)` with the handle of the running virtual_machine on success
/// * `Err(AinariError)` with an appropriate error on failure
async fn create_and_boot_vm(
    uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<VmHandle, AinariError> {
    let virtual_machine_data = virtual_machine_table::get_virtual_machine(uuid, context)
        .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))?;
    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;

    // get public-key, which is injected into the virtual_machine
    let public_key_resp = get_public_key(
        &endpoints.omamori,
        &session.token(context).await?,
        &config::INTERNAL_API_KEY,
        &virtual_machine_data.public_key_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;

    // prepare disks of the virtual_machine
    let (vm_dir, temp_dir) = prepare_directories(&virtual_machine_data.uuid).await?;
    let disk_type = virtual_machine_data
        .disk_type()
        .map_err(|e| AinariError::internal(format!("Invalid disk-type of VM {uuid}: {e}")))?;
    let root_disk_path = match disk_type {
        DiskType::Local => {
            download_and_convert_image(
                &endpoints,
                &virtual_machine_data.image_uuid,
                &temp_dir,
                &vm_dir,
                virtual_machine_data.disk_size,
                context,
                session,
            )
            .await?
        }
        DiskType::Volume => {
            prepare_volume(
                &endpoints,
                &virtual_machine_data,
                &temp_dir,
                context,
                session,
            )
            .await?
        }
    };
    let seed_path = create_seed_file(
        &vm_dir,
        &virtual_machine_data.uuid,
        &public_key_resp.public_key,
        &virtual_machine_data.internal_ip,
        &virtual_machine_data.mac_address,
    )?;

    log::info!("Start creation of VM {uuid}");
    let (client, vm_pid) =
        spawn_vmm_with_vm(uuid, &virtual_machine_data, &root_disk_path, &seed_path).await?;

    log::info!(
        "Booting VM {uuid} attached to {}",
        virtual_machine_data.tap_name
    );
    client
        .boot_vm()
        .await
        .map_err(|e| AinariError::internal(format!("Boot VM {uuid} failed: {e:?}")))?;

    // the virtual_machine runs now, so its disks are stored and it is marked as running
    virtual_machine_table::update_virtual_machine(
        uuid,
        &virtual_machine_data.image_uuid,
        &virtual_machine_data.public_key_uuid,
        &seed_path,
        Some(root_disk_path),
        context,
    )
    .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))?;
    super::set_vm_state(uuid, VirtualMachineState::Running, context)?;

    log::info!("New VM {uuid} started");

    Ok(VmHandle {
        tap_name: virtual_machine_data.tap_name,
        socket_path: super::vm_socket_path(uuid),
        pid: vm_pid,
    })
}

/// Time, which a new cloud-hypervisor process gets to answer on its API-socket
const VMM_SOCKET_TIMEOUT: Duration = Duration::from_secs(10);
/// Time between two checks, if a new cloud-hypervisor process answers on its API-socket
const VMM_SOCKET_POLL_INTERVAL: Duration = Duration::from_millis(100);
/// Number of starts of a cloud-hypervisor process, which exits before its API-socket is ready
const VMM_SPAWN_ATTEMPTS: u32 = 3;
/// Time before a cloud-hypervisor process is started again, after the last one exited early
const VMM_SPAWN_RETRY_DELAY: Duration = Duration::from_secs(1);

/// Result of the wait for the API-socket of a new cloud-hypervisor process
enum VmmStart {
    /// The process answers on its API-socket
    Ready,
    /// The process exited, before it answered
    Exited(std::process::ExitStatus),
}

/// Starts a new cloud-hypervisor process and waits, until it answers on its API-socket
///
/// The socket-file alone is no sign, that the process accepts connections yet. After the guest
/// of a previous process powered itself off, like for a reboot, the previous process removes its
/// API-socket, before it is completely gone, so the new process can exit early, because the
/// socket is still in use. Such a process is started again.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `socket_path` - Path of the API-socket of the new process
/// * `client` - Client of the API-socket
///
/// # Returns
/// * `Ok(Child)` with the process, which answers on its API-socket
/// * `Err(AinariError)` if the process could not be started or didn't answer in time
async fn spawn_ready_vmm(
    uuid: &Uuid,
    socket_path: &str,
    client: &SocketBasedApiClient,
) -> Result<std::process::Child, AinariError> {
    for attempt in 1..=VMM_SPAWN_ATTEMPTS {
        let _ = fs::remove_file(socket_path);
        let mut child = Command::new(&config::CONFIG.hypervisor.binary_path)
            .arg("--api-socket")
            .arg(socket_path)
            .spawn()
            .map_err(|e| AinariError::internal(format!("Failed to spawn VMM: {e}")))?;

        match wait_for_vmm_api(&mut child, socket_path, client).await {
            Ok(VmmStart::Ready) => return Ok(child),
            Ok(VmmStart::Exited(status)) => {
                log::warn!(
                    "VMM of VM {uuid} exited with {status} before its API-socket was ready \
                     (attempt {attempt}/{VMM_SPAWN_ATTEMPTS})"
                );
                tokio::time::sleep(VMM_SPAWN_RETRY_DELAY).await;
            }
            Err(e) => {
                // the process would stay without a virtual_machine otherwise
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        }
    }

    Err(AinariError::internal(format!(
        "VMM of VM {uuid} exited {VMM_SPAWN_ATTEMPTS} times before its API-socket was ready"
    )))
}

/// Waits, until a new cloud-hypervisor process answers on its API-socket or exits
///
/// # Arguments
/// * `child` - The new process
/// * `socket_path` - Path of the API-socket of the process
/// * `client` - Client of the API-socket
///
/// # Returns
/// * `Ok(VmmStart)` if the process answers or exited
/// * `Err(AinariError)` if it didn't answer within `VMM_SOCKET_TIMEOUT`
async fn wait_for_vmm_api(
    child: &mut std::process::Child,
    socket_path: &str,
    client: &SocketBasedApiClient,
) -> Result<VmmStart, AinariError> {
    let deadline = Instant::now() + VMM_SOCKET_TIMEOUT;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Ok(VmmStart::Exited(status));
        }
        if Path::new(socket_path).exists() && client.vmm_ping_get().await.is_ok() {
            return Ok(VmmStart::Ready);
        }
        if Instant::now() >= deadline {
            return Err(AinariError::internal(format!(
                "VMM didn't answer on its API-socket '{socket_path}' within {}s",
                VMM_SOCKET_TIMEOUT.as_secs()
            )));
        }
        tokio::time::sleep(VMM_SOCKET_POLL_INTERVAL).await;
    }
}

/// Starts a new cloud-hypervisor process and creates the virtual_machine in it, without booting
/// it
///
/// This is used for the creation of a new virtual_machine and to start a stopped one again,
/// because cloud-hypervisor exits, when the guest powers itself off. The configuration is always
/// built from the database-entry, so the virtual_machine gets the same disks, network and
/// resources every time. The process is reaped in a separate thread, when it exits.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `virtual_machine_data` - Database-entry of the virtual_machine
/// * `root_disk_path` - Path of the root-disk of the virtual_machine
/// * `seed_path` - Path of the cloud-init seed-image of the virtual_machine
///
/// # Returns
/// * `Ok((SocketBasedApiClient, u32))` with the client of the API-socket and the process-id
/// * `Err(AinariError)` if the process could not be started or the virtual_machine not created
pub(super) async fn spawn_vmm_with_vm(
    uuid: &Uuid,
    virtual_machine_data: &VirtualMachineEntry,
    root_disk_path: &str,
    seed_path: &str,
) -> Result<(SocketBasedApiClient, u32), AinariError> {
    let socket_path = super::vm_socket_path(uuid);
    let client = socket_based_api_client(&socket_path);
    let mut child = spawn_ready_vmm(uuid, &socket_path, &client).await?;
    let vm_config = build_vm_config(uuid, virtual_machine_data, root_disk_path, seed_path);

    log::info!(
        "Creating VM {uuid} attached to {}",
        virtual_machine_data.tap_name
    );
    if let Err(e) = client.create_vm(vm_config).await {
        // the process would stay without a virtual_machine otherwise
        let _ = child.kill();
        let _ = child.wait();
        return Err(AinariError::internal(format!(
            "Create VM {uuid} failed: {e:?}"
        )));
    }

    Ok((client, reap_vmm(child)))
}

/// Starts a new cloud-hypervisor process without a virtual_machine
///
/// This is used by the target of a live migration, whose virtual_machine is created by
/// cloud-hypervisor from the received state of the source. The process is reaped in a separate
/// thread, when it exits.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
///
/// # Returns
/// * `Ok((SocketBasedApiClient, u32))` with the client of the API-socket and the process-id
/// * `Err(AinariError)` if the process could not be started
pub(super) async fn spawn_empty_vmm(
    uuid: &Uuid,
) -> Result<(SocketBasedApiClient, u32), AinariError> {
    let socket_path = super::vm_socket_path(uuid);
    let client = socket_based_api_client(&socket_path);
    let child = spawn_ready_vmm(uuid, &socket_path, &client).await?;
    Ok((client, reap_vmm(child)))
}

/// Waits for the end of a cloud-hypervisor process in a separate thread, so it doesn't stay a
/// zombie.
///
/// # Arguments
/// * `child` - The process
///
/// # Returns
/// The process-id of the process.
fn reap_vmm(mut child: std::process::Child) -> u32 {
    // `wait` blocks, so it runs in a plain thread instead of an async task to not block the async
    // runtime
    let vm_pid = child.id();
    std::thread::spawn(move || {
        if let Err(e) = child.wait() {
            log::error!("Failed to wait for VMM-process {vm_pid}: {e}");
        }
    });
    vm_pid
}

/// Builds the configuration of a virtual_machine for cloud-hypervisor
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `virtual_machine_data` - Database-entry of the virtual_machine
/// * `root_disk_path` - Path of the root-disk of the virtual_machine
/// * `seed_path` - Path of the cloud-init seed-image of the virtual_machine
///
/// # Returns
/// The configuration of the virtual_machine
fn build_vm_config(
    uuid: &Uuid,
    virtual_machine_data: &VirtualMachineEntry,
    root_disk_path: &str,
    seed_path: &str,
) -> VmConfig {
    VmConfig {
        payload: PayloadConfig {
            firmware: Some(config::CONFIG.hypervisor.firmware_path.clone()),
            ..Default::default()
        },
        cpus: Some(CpusConfig {
            boot_vcpus: virtual_machine_data.number_of_cores,
            max_vcpus: virtual_machine_data.number_of_cores,
            ..Default::default()
        }),
        memory: Some(MemoryConfig {
            size: virtual_machine_data.memory_size,
            ..Default::default()
        }),
        // write the output of the serial console into a log-file
        console: Some(ConsoleConfig {
            mode: ConsoleMode::Null,
            ..Default::default()
        }),
        serial: Some(SerialConfig {
            mode: ConsoleMode::File,
            file: Some(super::vm_serial_log_path(uuid)),
            ..Default::default()
        }),
        // No checksum offloading: the gateways rewrite addresses with
        // incremental checksum updates, which are only correct on complete
        // checksums. With offloading the VM hands over a partial one, and on
        // a path where nobody finishes it (e.g. VM -> floating IP of another
        // VM through the host) the receiver drops the packet. TSO and UFO
        // depend on checksum offloading, so they go as well.
        net: Some(vec![NetConfig {
            tap: Some(virtual_machine_data.tap_name.clone()),
            mac: Some(virtual_machine_data.mac_address.clone()),
            offload_csum: Some(false),
            offload_tso: Some(false),
            offload_ufo: Some(false),
            ..Default::default()
        }]),
        // writable root-disk and read-only cloud-init seed-image. cloud-hypervisor doesn't detect
        // the format of the images anymore, so it is set explicitly. Both are raw-images, the
        // root-disk is converted by qemu-img and the seed-image is an ISO-image of cloud-localds.
        // A volume is opened with direct-io, so no data of it stays in the page-cache of this
        // host, which is required, when the virtual_machine is moved to another host.
        disks: Some(vec![
            DiskConfig {
                path: Some(root_disk_path.to_owned()),
                readonly: Some(false),
                image_type: Some(ImageType::Raw),
                direct: is_volume(virtual_machine_data).then_some(true),
                ..Default::default()
            },
            DiskConfig {
                path: Some(seed_path.to_owned()),
                readonly: Some(true),
                image_type: Some(ImageType::Raw),
                ..Default::default()
            },
        ]),
        ..Default::default()
    }
}

/// Checks, if the root-disk of a virtual_machine is a volume.
///
/// # Arguments
/// * `virtual_machine_data` - Database-entry of the virtual_machine
///
/// # Returns
/// True, if the root-disk is a volume.
fn is_volume(virtual_machine_data: &VirtualMachineEntry) -> bool {
    virtual_machine_data.disk_type() == Ok(DiskType::Volume)
}

/// Attaches and opens the volume of a virtual_machine and installs the image into a new volume.
///
/// The volume is only confirmed as attached and initialized in ryokan, after the image was
/// written, so a volume, whose installation failed, gets the image again, when it is used by the
/// next virtual_machine.
///
/// # Arguments
/// * `endpoints` - Endpoints of the other components
/// * `virtual_machine_data` - Database-entry of the virtual_machine
/// * `temp_dir` - Directory for the intermediate image-files
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(String)` with the path of the device of the opened volume
/// * `Err(AinariError)` with an appropriate error on failure
async fn prepare_volume(
    endpoints: &Endpoints,
    virtual_machine_data: &VirtualMachineEntry,
    temp_dir: &str,
    context: &UserContext,
    session: &TaskSession,
) -> Result<String, AinariError> {
    let uuid = virtual_machine_data.uuid;
    let volume_uuid = virtual_machine_data
        .volume_uuid
        .ok_or_else(|| AinariError::internal(format!("VM {uuid} has no volume")))?;
    let opened = attach_and_open_volume(endpoints, &uuid, &volume_uuid, context, session).await?;

    // a new volume gets the image, a used one already contains the system of the virtual_machine
    if !virtual_machine_data.image_uuid.is_nil() {
        let image_path = download_image(
            endpoints,
            &virtual_machine_data.image_uuid,
            temp_dir,
            context,
            session,
        )
        .await?;
        let result = write_image_to_device(&image_path, &opened.device_path);
        let _ = fs::remove_file(&image_path);
        result?;
    }

    confirm_volume_attached(
        &endpoints.ryokan,
        &session.token(context).await?,
        &config::INTERNAL_API_KEY,
        &volume_uuid,
        &uuid,
        true,
        config::CONFIG.skip_tls_verification,
    )
    .await?;

    Ok(opened.device_path)
}

/// Attaches a volume to a virtual_machine of this host in ryokan and opens it with its key.
///
/// It is used by the creation and by the start of a virtual_machine, whose volume is not open
/// anymore, like after a restart of the host. A volume, which is already attached by the
/// virtual_machine on this host, is accepted again by ryokan.
///
/// # Arguments
/// * `endpoints` - Endpoints of the other components
/// * `vm_uuid` - Unique identifier of the virtual_machine
/// * `volume_uuid` - Unique identifier of the volume
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(OpenedVolume)` with the opened volume
/// * `Err(AinariError)` with an appropriate error on failure
pub(super) async fn attach_and_open_volume(
    endpoints: &Endpoints,
    vm_uuid: &Uuid,
    volume_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<OpenedVolume, AinariError> {
    let token = session.token(context).await?;
    let attachment = attach_volume(
        &endpoints.ryokan,
        &token,
        &config::INTERNAL_API_KEY,
        volume_uuid,
        vm_uuid,
        &host_uuid()?,
        config::CONFIG.skip_tls_verification,
    )
    .await?;

    // the key is only kept in memory and given to the neko over stdin
    let key = get_secret_payload(
        &endpoints.omamori,
        &token,
        &attachment.volume.secret_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;
    volume::open_volume(&attachment, &key).await
}

/// Writes an image into the device of a volume.
///
/// The volume has to be at least as big as the virtual size of the image. A bigger volume keeps
/// the rest of its space, which the guest uses by growing its partition with cloud-init.
///
/// # Arguments
/// * `image_path` - Path of the decrypted qcow2-image
/// * `device_path` - Path of the device of the opened volume
///
/// # Returns
/// * `Ok(())` on success
/// * `Err(AinariError)` if the volume is too small or the conversion failed
fn write_image_to_device(image_path: &str, device_path: &str) -> Result<(), AinariError> {
    let image_size = image_virtual_size(image_path)?;
    let device_size = device_size(device_path)?;
    if image_size > device_size {
        return Err(AinariError::InvalidInput(format!(
            "The volume has {device_size} bytes, but the image needs {image_size} bytes."
        )));
    }

    // the device exists already, so qemu-img must not create the target
    super::run_command(
        "qemu-img",
        &[
            "convert",
            "-n",
            "-f",
            "qcow2",
            "-O",
            "raw",
            image_path,
            device_path,
        ],
    )
}

/// Reads the virtual size of a qcow2-image.
///
/// # Arguments
/// * `image_path` - Path of the image
///
/// # Returns
/// * `Ok(u64)` with the size in bytes
/// * `Err(AinariError)` if qemu-img failed or returned no size
fn image_virtual_size(image_path: &str) -> Result<u64, AinariError> {
    let output = Command::new("qemu-img")
        .args(["info", "--output=json", "-f", "qcow2", image_path])
        .output()
        .map_err(|e| AinariError::internal(format!("Failed to execute qemu-img process: {e}")))?;
    if !output.status.success() {
        return Err(AinariError::internal(format!(
            "qemu-img info failed with exit status: {}",
            output.status
        )));
    }
    parse_virtual_size(&String::from_utf8_lossy(&output.stdout))
}

/// Reads the virtual size out of the json-output of `qemu-img info`.
///
/// # Arguments
/// * `info` - The json-output
///
/// # Returns
/// * `Ok(u64)` with the size in bytes
/// * `Err(AinariError)` if the output contains no size
fn parse_virtual_size(info: &str) -> Result<u64, AinariError> {
    serde_json::from_str::<serde_json::Value>(info)
        .ok()
        .and_then(|info| info.get("virtual-size")?.as_u64())
        .ok_or_else(|| AinariError::internal("qemu-img info returned no virtual size".to_string()))
}

/// Reads the size of a block-device.
///
/// # Arguments
/// * `device_path` - Path of the device
///
/// # Returns
/// * `Ok(u64)` with the size in bytes
/// * `Err(AinariError)` if the device can't be read
fn device_size(device_path: &str) -> Result<u64, AinariError> {
    let mut device = fs::File::open(device_path)
        .map_err(|e| AinariError::internal(format!("Failed to open {device_path}: {e}")))?;
    device
        .seek(SeekFrom::End(0))
        .map_err(|e| AinariError::internal(format!("Failed to read size of {device_path}: {e}")))
}

/// Creates the directories for the files of a virtual_machine
///
/// # Arguments
/// * `vm_uuid` - Unique identifier of the virtual_machine
///
/// # Returns
/// * `Ok((String, String))` with the paths of the vm-directory and the temp-directory on success
/// * `Err(AinariError)` with an appropriate error on failure
async fn prepare_directories(vm_uuid: &Uuid) -> Result<(String, String), AinariError> {
    let vm_dir = super::vm_directory(vm_uuid);
    create_directory(&vm_dir).await?;

    let temp_dir = super::vm_temp_directory(vm_uuid);
    create_directory(&temp_dir).await?;

    Ok((vm_dir, temp_dir))
}

/// Returns the instance-id of the cloud-init seed-image of a virtual_machine.
///
/// cloud-init applies the network-config and the ssh-key only at the first boot of an instance,
/// which it recognizes by the instance-id. The root-disk of a backup or a snapshot was already
/// booted, so its virtual_machine only gets its addresses, if the instance-id changes, when they
/// change, like when it is restored with a new UUID or new addresses. A virtual_machine, which
/// keeps its UUID and addresses, like after a migration, keeps its instance-id as well.
///
/// # Arguments
/// * `vm_uuid` - Unique identifier of the virtual_machine
/// * `internal_ip` - Internal address of the virtual_machine
/// * `mac_address` - MAC-address of the network-interface of the virtual_machine
///
/// # Returns
/// The instance-id
fn instance_id(vm_uuid: &Uuid, internal_ip: &Ipv4Addr, mac_address: &str) -> String {
    format!(
        "{vm_uuid}-{}-{internal_ip}",
        mac_address.replace(':', "").to_lowercase()
    )
}

/// Creates the cloud-init seed-image with the network-config and user-data of a virtual_machine
///
/// # Arguments
/// * `vm_dir` - Directory of the virtual_machine, where the seed-image is written to
/// * `vm_uuid` - Unique identifier of the virtual_machine, which is part of its instance-id
/// * `public_key` - Public ssh-key, which is added to the authorized keys of the virtual_machine
/// * `internal_ip` - Internal address of the virtual_machine
/// * `mac_address` - MAC-address of the network-interface of the virtual_machine
///
/// # Returns
/// * `Ok(String)` with the path of the seed-image on success
/// * `Err(AinariError)` with an appropriate error on failure
fn create_seed_file(
    vm_dir: &str,
    vm_uuid: &Uuid,
    public_key: &str,
    internal_ip: &Ipv4Addr,
    mac_address: &str,
) -> Result<String, AinariError> {
    let network_config_path = format!("{vm_dir}/network-config");
    let user_data_path = format!("{vm_dir}/user-data");
    let meta_data_path = format!("{vm_dir}/meta-data");
    let seed_path = format!("{vm_dir}/seed.iso");

    // the gateway is the first address of the /24 network of the virtual_machine
    let [a, b, c, _] = internal_ip.octets();
    let gateway = Ipv4Addr::new(a, b, c, 1);

    // json-strings are valid double-quoted yaml-strings, so this escapes the values properly
    let quoted_mac_address = serde_json::to_string(mac_address)
        .map_err(|e| AinariError::internal(format!("Failed to quote mac-address: {e}")))?;
    let quoted_public_key = serde_json::to_string(public_key.trim())
        .map_err(|e| AinariError::internal(format!("Failed to quote public-key: {e}")))?;

    let network_config = format!(
        "version: 2
ethernets:
  eth0:
    match:
      macaddress: {quoted_mac_address}
    addresses:
      - {internal_ip}/24
    gateway4: {gateway}
    nameservers:
      addresses: [8.8.8.8]
"
    );

    // no password is set, so the password of the default-user stays locked and only the login
    // with the ssh-key is possible
    let user_data = format!(
        "#cloud-config
ssh_pwauth: false
ssh_authorized_keys:
  - {quoted_public_key}
"
    );

    fs::write(&network_config_path, network_config).map_err(|e| {
        AinariError::internal(format!("Failed to write {network_config_path}: {e}"))
    })?;
    fs::write(&user_data_path, user_data)
        .map_err(|e| AinariError::internal(format!("Failed to write {user_data_path}: {e}")))?;
    // without meta-data, cloud-localds gives every seed-image the same instance-id
    let meta_data = format!(
        "instance-id: {}\n",
        instance_id(vm_uuid, internal_ip, mac_address)
    );
    fs::write(&meta_data_path, meta_data)
        .map_err(|e| AinariError::internal(format!("Failed to write {meta_data_path}: {e}")))?;

    // combine network-config and user-data into the seed-image
    if let Err(e) = super::run_command(
        "cloud-localds",
        &[
            "-N",
            &network_config_path,
            &seed_path,
            &user_data_path,
            &meta_data_path,
        ],
    ) {
        let _ = fs::remove_file(&seed_path);
        return Err(e);
    }

    Ok(seed_path)
}

/// Downloads an image from onsen, decrypts it and converts it into a raw boot-disk
///
/// # Arguments
/// * `endpoints` - Endpoints of the other components
/// * `image_uuid` - Unique identifier of the image to download
/// * `temp_dir` - Directory for the intermediate encrypted and decrypted image-files
/// * `target_dir` - Directory where the converted boot-disk is written to
/// * `disk_size` - Size in GiB, by which the boot-disk is increased
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(String)` with the path of the converted boot-disk on success
/// * `Err(AinariError)` with an appropriate error on failure
async fn download_and_convert_image(
    endpoints: &Endpoints,
    image_uuid: &Uuid,
    temp_dir: &str,
    target_dir: &str,
    disk_size: i64,
    context: &UserContext,
    session: &TaskSession,
) -> Result<String, AinariError> {
    let local_file_path = download_image(endpoints, image_uuid, temp_dir, context, session).await?;
    let local_converted_file_path = format!("{target_dir}/boot_disk");

    // convert image into raw boot-disk and delete decrypted file again
    let convert_result = convert_image(&local_file_path, &local_converted_file_path, disk_size);
    let _ = fs::remove_file(&local_file_path);
    if let Err(e) = convert_result {
        let _ = fs::remove_file(&local_converted_file_path);
        return Err(e);
    }

    Ok(local_converted_file_path)
}

/// Downloads an image from onsen and decrypts it
///
/// # Arguments
/// * `endpoints` - Endpoints of the other components
/// * `image_uuid` - Unique identifier of the image to download
/// * `temp_dir` - Directory for the encrypted and decrypted image-files
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(String)` with the path of the decrypted image on success, which the caller removes
/// * `Err(AinariError)` with an appropriate error on failure
async fn download_image(
    endpoints: &Endpoints,
    image_uuid: &Uuid,
    temp_dir: &str,
    context: &UserContext,
    session: &TaskSession,
) -> Result<String, AinariError> {
    // get image information
    let image_resp = get_image(
        &endpoints.ryokan,
        &session.token(context).await?,
        &config::INTERNAL_API_KEY,
        image_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;

    // create file-paths
    let local_file_path = format!("{temp_dir}/{}", image_resp.uuid);
    let local_encrypted_file_path = format!("{local_file_path}_encrypted");

    // download encrypted image
    storage::download_file(
        &image_resp.onsen_address,
        &session.token(context).await?,
        &config::INTERNAL_API_KEY,
        &image_resp.file_path,
        &local_encrypted_file_path,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| {
        let _ = fs::remove_file(&local_encrypted_file_path);
        AinariError::internal(format!("Failed to download image-file from onsen: {e}"))
    })?;

    // decrypt image
    let decrypt_result = match get_secret_payload(
        &endpoints.omamori,
        &session.token(context).await?,
        &image_resp.secret_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await
    {
        Ok(secret) => decrypt_file(&local_encrypted_file_path, &local_file_path, &secret).await,
        Err(e) => Err(e),
    };

    // delete encrypted file again
    let _ = fs::remove_file(&local_encrypted_file_path);
    if let Err(e) = decrypt_result {
        let _ = fs::remove_file(&local_file_path);
        return Err(e);
    }

    Ok(local_file_path)
}

/// Converts a qcow2-image into a raw-image and increases its size by the given disk-size
///
/// # Arguments
/// * `input_path` - Path of the qcow2-image
/// * `output_path` - Path of the new raw-image
/// * `disk_size` - Size in GiB, by which the raw-image is increased
///
/// # Returns
/// * `Ok(())` on success
/// * `Err(AinariError)` with an appropriate error on failure
fn convert_image(input_path: &str, output_path: &str, disk_size: i64) -> Result<(), AinariError> {
    super::run_command(
        "qemu-img",
        &[
            "convert",
            "-f",
            "qcow2",
            "-O",
            "raw",
            input_path,
            output_path,
        ],
    )?;
    super::run_command(
        "qemu-img",
        &["resize", output_path, &format!("+{disk_size}G")],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_virtual_size() {
        let info = r#"{"virtual-size": 2361393152, "filename": "image", "format": "qcow2"}"#;
        assert_eq!(parse_virtual_size(info).ok(), Some(2361393152));
        assert!(parse_virtual_size("{}").is_err());
        assert!(parse_virtual_size("not json").is_err());
    }

    #[test]
    fn test_instance_id() {
        let uuid = Uuid::new_v4();
        let ip = Ipv4Addr::new(192, 168, 100, 3);
        let id = instance_id(&uuid, &ip, "02:00:00:00:00:02");
        assert_eq!(id, format!("{uuid}-020000000002-192.168.100.3"));

        // the same virtual_machine with the same addresses keeps its instance-id
        assert_eq!(instance_id(&uuid, &ip, "02:00:00:00:00:02"), id);
        // a new UUID or new addresses give a new instance, so cloud-init applies them
        assert_ne!(instance_id(&Uuid::new_v4(), &ip, "02:00:00:00:00:02"), id);
        assert_ne!(
            instance_id(&uuid, &Ipv4Addr::new(192, 168, 100, 5), "02:00:00:00:00:02"),
            id
        );
        assert_ne!(instance_id(&uuid, &ip, "02:00:00:00:00:05"), id);
    }
}
