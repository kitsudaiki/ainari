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

use std::net::Ipv4Addr;

use actix_web::web::Json;
use apistos::actix::CreatedJson;
use apistos::api_operation;
use uuid::Uuid;
use validator::Validate;

use crate::config;
use crate::core::mls::{grant_membership, is_encrypted, network_encrypted};
use crate::core::routing::{
    create_overlay_route, edge_underlay_address, host_underlay_address, torii_of_host,
    underlay_address,
};
use crate::database::address_table;
use crate::database::address_table::{AddressEntry, PredefinedAddressError};
use crate::database::host_table;
use crate::database::host_table::{HostEntry, HostResources};
use crate::database::meta_virtual_machine_table;
use crate::database::network_table;
use crate::database::vm_type_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::route_structs::RouteReq;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::virtual_machine_structs::*;
use ainari_clients::endpoints::*;
use ainari_clients::network_interface as network_interface_clients;
use ainari_clients::proxy as proxy_clients;
use ainari_clients::quota::get_quota;
use ainari_clients::route as route_clients;
use ainari_clients::virtual_machine as virtual_machine_clients;
use ainari_common::config::Endpoints;
use ainari_common::enums::DbError;

/// Reserves a new virtual_machine on one of the sakura-hosts
///
/// The virtual_machine is only reserved here: it gets a host, an address with a TAP-device on the
/// gateways and a proxy, but no image and no public-key yet. It is created and booted by the
/// create-endpoint of the sakura-host afterwards.
///
/// # Arguments
/// * `body` - Values of the new virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(CreatedJson<VirtualMachineResp>)` with the reserved virtual_machine on success
/// * `Err(ErrorResponse)` with an appropriate error on failure
#[api_operation(
    tag = "virtual_machine",
    summary = "Reserve new virtual_machine",
    description = r###"Reserve a new virtual_machine together with its address within the given network.

The number of cores, the memory and the size of a local root-disk of the virtual_machine are taken
from the given vm-type. The virtual_machine is placed on a random sakura-host, which has enough
free cores, memory and disk-space for it. With `disk_type` `VOLUME` the root-disk is a volume
instead, so no local disk-space is checked or allocated on the host. The image, the public-key and
the volume are not set here, but by the following create-call of the sakura-host.

With `host_uuid` an admin places the virtual_machine on this specific sakura-host instead. The
request fails with `409`, if the host has not enough free resources or its isolation doesn't
match `isolated_host`, and with `404`, if the host doesn't exist. Other users are not allowed
to set `host_uuid`."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn reserve_virtual_machine(
    body: Json<VirtualMachineCreateReq>,
    context: UserContext,
) -> Result<CreatedJson<VirtualMachineResp>, ErrorResponse> {
    // validate incoming json
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    // only an admin decides about the placement of a virtual_machine
    if body.host_uuid.is_some() {
        check_admin_context(&context)?;
    }

    // the vm-type defines the number of cores, the memory and the local disk of the
    // virtual_machine
    let vm_type = vm_type_table::get_vm_type(&body.vm_type_uuid).map_err(|e| {
        map_db_uuid_get_delete_error("vm-type", &body.vm_type_uuid, e, Some(&context))
    })?;

    let request = ReserveRequest {
        uuid: None,
        name: body.name.clone(),
        network_uuid: body.network_uuid,
        number_of_cores: vm_type.number_of_cores,
        memory_size: vm_type.amount_of_memory,
        disk_type: body.disk_type,
        disk_size: allocated_disk_size(body.disk_type, vm_type.disk_size),
        isolated_host: body.isolated_host,
        host_uuid: body.host_uuid,
        internal_ip: None,
        mac_address: None,
    };
    Ok(CreatedJson(reserve(&request, &context).await?))
}

/// Returns the local disk-space, which a virtual_machine allocates on its sakura-host.
///
/// # Arguments
/// * `disk_type` - Kind of the root-disk of the virtual_machine
/// * `disk_size` - Size of a local root-disk in GiB
///
/// # Returns
/// The disk-size for a local root-disk, 0 for a volume, which doesn't use local disk-space.
pub fn allocated_disk_size(disk_type: DiskType, disk_size: i64) -> i64 {
    match disk_type {
        DiskType::Local => disk_size,
        DiskType::Volume => 0,
    }
}

/// Values of a virtual_machine, which is reserved.
pub struct ReserveRequest {
    /// Predefined UUID of the virtual_machine, otherwise sakura generates one
    pub uuid: Option<Uuid>,
    pub name: String,
    pub network_uuid: Uuid,
    pub number_of_cores: i32,
    /// memory of the virtual_machine in MiB
    pub memory_size: i64,
    /// Kind of the root-disk of the virtual_machine
    pub disk_type: DiskType,
    /// size of the local root-disk of the virtual_machine in GiB, 0 for a volume
    pub disk_size: i64,
    /// Place the virtual_machine on a host, which is isolated for the project
    pub isolated_host: bool,
    /// Sakura-host, which has to run the virtual_machine, instead of a randomly selected one
    pub host_uuid: Option<Uuid>,
    /// Predefined internal IP-address, otherwise the next free one is used
    pub internal_ip: Option<Ipv4Addr>,
    /// Predefined MAC-address, otherwise the next free one is used
    pub mac_address: Option<String>,
}

/// Reserves a new virtual_machine on one of the sakura-hosts.
///
/// This is shared by the reservation of the users and the internal one of other components, for
/// example to restore a virtual_machine from a backup with its original UUID and addresses.
///
/// # Arguments
/// * `request` - Values of the new virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(VirtualMachineResp)` with the reserved virtual_machine on success
/// * `Err(ErrorResponse)` with an appropriate error on failure
pub async fn reserve(
    request: &ReserveRequest,
    context: &UserContext,
) -> Result<VirtualMachineResp, ErrorResponse> {
    // the sakura-host expects the memory in bytes
    let memory_size_bytes = request
        .memory_size
        .checked_mul(1024 * 1024)
        .ok_or_else(|| {
            ErrorResponse::BadRequest("Invalid input: memory_size is too large".to_string())
        })?;

    // a predefined UUID is checked, before anything is allocated
    if let Some(uuid) = &request.uuid {
        check_predefined_uuid(uuid, context)?;
    }

    check_quota(context).await?;

    // TODO: add check if network-, image- and public-key-uuid exist

    let (selected_host, allocated_resources) = select_host(
        request.number_of_cores,
        request.memory_size,
        request.disk_size,
        request.isolated_host,
        request.host_uuid.as_ref(),
        context,
    )?;

    // parse uuid-string
    let sakura_uuid = selected_host.uuid;

    // give the allocated resources back to the host, if the virtual_machine can not be reserved
    let (virtual_machine_resp, proxy_uuid) = match prepare_selected_host(
        &selected_host,
        request,
        request.number_of_cores,
        memory_size_bytes,
        context,
    )
    .await
    {
        Ok(result) => result,
        Err(e) => {
            if host_table::release_host_resources(&sakura_uuid, &allocated_resources).is_err() {
                log::error!("Failed to release resources of host with UUID '{sakura_uuid}'.");
            }
            return Err(e);
        }
    };

    let virtual_machine_uuid = virtual_machine_resp.uuid;

    // add new virtual_machine to database
    meta_virtual_machine_table::add_new_meta_virtual_machine(
        &virtual_machine_uuid,
        &request.name,
        &sakura_uuid,
        &proxy_uuid,
        request.disk_type,
        &allocated_resources,
        context,
    )
    .map_err(|e| {
        map_db_write_error(
            &format!("add virtual_machine with UUID '{virtual_machine_uuid}' to database"),
            e,
            Some(context),
        )
    })?;

    Ok(virtual_machine_resp)
}

/// Checks, if a virtual_machine can be reserved with a predefined UUID.
///
/// # Arguments
/// * `uuid` - The predefined UUID
/// * `context` - User context with the project of the new virtual_machine
///
/// The UUID of a deleted virtual_machine is free again for every project.
///
/// # Returns
/// * `Ok(())` - The UUID can be used
/// * `Err(ErrorResponse::Conflict)` - The UUID is used by another virtual_machine
fn check_predefined_uuid(uuid: &Uuid, context: &UserContext) -> Result<(), ErrorResponse> {
    let exists = meta_virtual_machine_table::meta_virtual_machine_exists(uuid)
        .map_err(|e| map_db_list_error("virtual_machines", e, Some(context)))?;
    if exists {
        return Err(ErrorResponse::Conflict(format!(
            "The UUID '{uuid}' is already used by another virtual_machine."
        )));
    }
    Ok(())
}

/// Selects the sakura-host, which runs the new virtual_machine, and allocates the resources of
/// the new virtual_machine on it
///
/// Only hosts, which have enough free cores, memory and disk-space for the new virtual_machine,
/// are considered (without local disk, the disk-space is not checked) and a random one of them is selected. With `isolated_host` only hosts, which
/// are isolated for the project of the context, are considered, otherwise only not isolated ones. The check and the allocation happen
/// atomically within the database, so parallel requests can not over-allocate a host.
///
/// # Arguments
/// * `number_of_cores` - Requested number of cores of the new virtual_machine
/// * `memory_size` - Requested memory of the new virtual_machine in MiB
/// * `disk_size` - Requested size of the local disk of the new virtual_machine in GiB, 0 for a
///   volume
/// * `isolated_host` - Use only hosts, which are isolated for the project of the context
/// * `host_uuid` - Use only this host, which was requested by an admin
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok((HostEntry, HostResources))` with the selected host and the resources allocated on it
/// * `Err(ErrorResponse)` if there is no host with enough free resources, the requested host
///   doesn't exist or the hosts can not be read from the database
fn select_host(
    number_of_cores: i32,
    memory_size: i64,
    disk_size: i64,
    isolated_host: bool,
    host_uuid: Option<&Uuid>,
    context: &UserContext,
) -> Result<(HostEntry, HostResources), ErrorResponse> {
    // an isolated host is requested for the project of the context
    let project_id = isolated_host.then(|| context.project_id.clone());

    let requested = HostResources {
        number_of_cores: i64::from(number_of_cores),
        memory_size,
        disk_space: disk_size,
        project_id,
    };

    match host_uuid {
        Some(host_uuid) => allocate_on_requested_host(host_uuid, requested, context),
        None => allocate_on_any_host(requested, context),
    }
}

/// Allocates the resources of the new virtual_machine on the host, which was requested by an
/// admin
///
/// The host has to fulfil the same conditions as a randomly selected one: it needs enough free
/// resources and its isolation has to match `isolated_host` of the request.
///
/// # Arguments
/// * `host_uuid` - The requested host
/// * `requested` - Resources of the new virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok((HostEntry, HostResources))` with the host and the resources allocated on it
/// * `Err(ErrorResponse)` with `NotFound` if the host doesn't exist, `Conflict` if it is not
///   suitable, otherwise an appropriate error on failure
fn allocate_on_requested_host(
    host_uuid: &Uuid,
    requested: HostResources,
    context: &UserContext,
) -> Result<(HostEntry, HostResources), ErrorResponse> {
    // an unknown host is a wrong request, not a lack of resources
    host_table::get_host(host_uuid, context)
        .map_err(|e| map_db_uuid_get_delete_error("sakura-host", host_uuid, e, Some(context)))?;

    match host_table::allocate_resources_on_host(host_uuid, &requested) {
        Ok(host) => Ok((host, requested)),
        Err(DbError::NotFound) => {
            log::error!(
                "Requested host '{host_uuid}' is not suitable for new virtual_machine: cores: {}, \
                 memory: {} MiB, disk: {} GiB, isolated for project: {:?}.",
                requested.number_of_cores,
                requested.memory_size,
                requested.disk_space,
                requested.project_id
            );
            Err(ErrorResponse::Conflict(format!(
                "Host '{host_uuid}' has not enough free resources for the virtual_machine or its \
                 isolation doesn't match the request."
            )))
        }
        Err(e) => Err(map_db_uuid_get_delete_error(
            "sakura-host",
            host_uuid,
            e,
            Some(context),
        )),
    }
}

/// Allocates the resources of the new virtual_machine on a random suitable host
///
/// # Arguments
/// * `requested` - Resources of the new virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok((HostEntry, HostResources))` with the selected host and the resources allocated on it
/// * `Err(ErrorResponse)` if there is no host with enough free resources or the hosts can not
///   be read from the database
fn allocate_on_any_host(
    requested: HostResources,
    context: &UserContext,
) -> Result<(HostEntry, HostResources), ErrorResponse> {
    match host_table::allocate_host_resources(&requested, context) {
        Ok(host) => Ok((host, requested)),
        Err(DbError::NotFound) => {
            // with project only isolated hosts are considered, which are not bound to another
            // project, so the reason of the error is different
            let host_kind = match &requested.project_id {
                Some(project_id) => format!("isolated host for project '{project_id}'"),
                None => "host".to_string(),
            };
            log::error!(
                "No {host_kind} with enough free resources for new virtual_machine: \
                 cores: {}, memory: {} MiB, disk: {} GiB.",
                requested.number_of_cores,
                requested.memory_size,
                requested.disk_space
            );
            let msg = match requested.project_id {
                Some(_) => {
                    "No isolated host with enough free resources is available for the project \
                     of the virtual_machine."
                }
                None => "No host with enough free resources for the virtual_machine.",
            };
            Err(ErrorResponse::Conflict(msg.to_string()))
        }
        Err(DbError::PermissionDenied) => Err(permission_denied_response()),
        Err(DbError::InternalError) => {
            ainari_api::report_internal_error!(
                Some(context),
                "Failed to select host for new virtual_machine from database."
            );
            Err(ErrorResponse::InternalError("Internal Error".to_string()))
        }
    }
}

/// Prepares everything, which the new virtual_machine requires on the selected sakura-host
///
/// This reserves the address of the virtual_machine, prepares its network on the gateways, creates
/// the entry of the virtual_machine on the sakura-host and makes it reachable by a proxy of the
/// torii.
///
/// # Arguments
/// * `selected_host` - Sakura-host, which runs the new virtual_machine
/// * `request` - Values of the new virtual_machine
/// * `memory_size_bytes` - Memory of the new virtual_machine in bytes, as expected by sakura
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok((VirtualMachineResp, Uuid))` with the new virtual_machine and the uuid of its proxy
/// * `Err(ErrorResponse)` with an appropriate error on failure
async fn prepare_selected_host(
    selected_host: &HostEntry,
    request: &ReserveRequest,
    number_of_cores: i32,
    memory_size_bytes: i64,
    context: &UserContext,
) -> Result<(VirtualMachineResp, Uuid), ErrorResponse> {
    // get the network of the virtual_machine to reserve an address within its subnet
    let network_data = network_table::get_network(&request.network_uuid, context).map_err(|e| {
        map_db_uuid_get_delete_error("network", &request.network_uuid, e, Some(context))
    })?;

    // reserve internal address, MAC-address and TAP-device-name for the virtual_machine. The
    // address of the selected host is stored with them, so the routes towards this
    // virtual_machine can be created on the other hosts of its network later. The tenant of the
    // network is stored with them as well: it is what keeps two networks, which use the same
    // subnet, apart in the datapath of the torii.
    let vm_address = address_table::reserve_predefined_address(
        &network_data.uuid,
        &network_data.subnet,
        &selected_host.address,
        request.internal_ip.as_ref(),
        request.mac_address.as_deref(),
        context,
    )
    .map_err(|e| match e {
        PredefinedAddressError::Conflict(msg) => ErrorResponse::Conflict(msg),
        PredefinedAddressError::InvalidInput(msg) => ErrorResponse::BadRequest(msg),
        PredefinedAddressError::Db(e) => map_db_register_error("mac", e, Some(context)),
    })?;

    // everything, which is prepared after the address was reserved, is removed again, if a later
    // step fails, so a failed reservation doesn't block the address, the MAC-address or the UUID
    // of the virtual_machine, like for the retry of a restore with other addresses
    let mut created_on_host = None;
    let result = finish_reservation(
        selected_host,
        request,
        number_of_cores,
        memory_size_bytes,
        &vm_address,
        network_data.disable_encryption,
        &mut created_on_host,
        context,
    )
    .await;
    if result.is_err() {
        rollback_reservation(
            selected_host,
            &network_data.uuid,
            &vm_address,
            created_on_host,
            context,
        )
        .await;
    }
    result
}

/// Prepares the network, the entry on the sakura-host and the proxy of a new virtual_machine,
/// whose address is already reserved.
///
/// # Arguments
/// * `selected_host` - Sakura-host, which runs the new virtual_machine
/// * `request` - Values of the new virtual_machine
/// * `number_of_cores` - Number of cores of the new virtual_machine
/// * `memory_size_bytes` - Memory of the new virtual_machine in bytes, as expected by sakura
/// * `vm_address` - Reserved address of the new virtual_machine
/// * `disable_encryption` - True, if the network of the virtual_machine is not encrypted
/// * `created_on_host` - Set to the UUID of the virtual_machine, as soon as the sakura-host has
///   created its entry, so a rollback knows, that it has to be deleted there
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok((VirtualMachineResp, Uuid))` with the new virtual_machine and the uuid of its proxy
/// * `Err(ErrorResponse)` with an appropriate error on failure
#[allow(clippy::too_many_arguments)]
async fn finish_reservation(
    selected_host: &HostEntry,
    request: &ReserveRequest,
    number_of_cores: i32,
    memory_size_bytes: i64,
    vm_address: &AddressEntry,
    disable_encryption: bool,
    created_on_host: &mut Option<Uuid>,
    context: &UserContext,
) -> Result<(VirtualMachineResp, Uuid), ErrorResponse> {
    // get endpoints from miko
    let miko_endpoint = &config::CONFIG.miko;
    let endpoints = get_endpoints(miko_endpoint, config::CONFIG.skip_tls_verification)
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    // prepare the network of the virtual_machine, so sakura can attach the virtual_machine to the
    // TAP-device, when it creates the virtual_machine later
    // a network with disabled encryption gets neither encrypted routes nor a MLS-group
    let encrypted = network_encrypted(disable_encryption);
    prepare_network(&endpoints, selected_host, vm_address, encrypted, context).await?;

    // send request to the selected sakura-host to create a virtual_machine
    let create_req = VirtualMachineInternalCreateReq {
        name: request.name.clone(),
        network_uuid: request.network_uuid,
        number_of_cores,
        memory_size: memory_size_bytes,
        disk_type: request.disk_type,
        disk_size: request.disk_size,
        internal_ip: vm_address.internal_ip,
        tap_name: vm_address.tap_name.clone(),
        mac_address: vm_address.mac_address.clone(),
        uuid: request.uuid,
    };
    let mut virtual_machine_resp = virtual_machine_clients::create_virtual_machine(
        &selected_host.address,
        &context.token,
        &config::INTERNAL_API_KEY,
        &create_req,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    *created_on_host = Some(virtual_machine_resp.uuid);

    // the UUID of the virtual_machine is only known now, so the address is linked with it
    // afterwards. The link is what a floating ip-address is attached by later.
    address_table::set_virtual_machine_of_address(&vm_address.uuid, &virtual_machine_resp.uuid)
        .map_err(|_| {
            ainari_api::report_internal_error!(
                Some(context),
                "Failed to link address '{}' with virtual_machine '{}' in database.",
                vm_address.uuid,
                virtual_machine_resp.uuid
            );
            ErrorResponse::InternalError("Internal Error".to_string())
        })?;

    // send request to torii to create a proxy. It forwards to the external api of the sakura-host,
    // so the clients can't reach its internal endpoints over the proxy.
    let proxy_resp = proxy_clients::create_proxy(
        &endpoints.torii,
        &context.token,
        &config::INTERNAL_API_KEY,
        &virtual_machine_resp.uuid,
        selected_host.proxy_target_address(),
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    // the address of the proxy, where the virtual_machine and its sakura-host are reachable
    virtual_machine_resp.torii_address = proxy_resp.address;

    // sakura provides the memory in bytes, but the api of hanami uses MiB
    virtual_machine_resp.memory_size /= 1024 * 1024;

    Ok((virtual_machine_resp, proxy_resp.uuid))
}

/// Removes everything of a failed reservation, which was prepared after the address of the
/// virtual_machine was reserved: the entry on the sakura-host, the routes on the gateways and the
/// address itself. Every step is done, also if an earlier one failed, and the errors are only
/// logged, because the error of the reservation is returned.
///
/// # Arguments
/// * `selected_host` - Sakura-host, which should have run the virtual_machine
/// * `network_uuid` - Network of the virtual_machine
/// * `vm_address` - Reserved address of the virtual_machine
/// * `created_on_host` - UUID of the virtual_machine, if the sakura-host has already created it
/// * `context` - User context containing authentication information
async fn rollback_reservation(
    selected_host: &HostEntry,
    network_uuid: &Uuid,
    vm_address: &AddressEntry,
    created_on_host: Option<Uuid>,
    context: &UserContext,
) {
    if let Some(virtual_machine_uuid) = created_on_host
        && let Err(e) = virtual_machine_clients::delete_virtual_machine(
            &selected_host.address,
            &context.token,
            &config::INTERNAL_API_KEY,
            &virtual_machine_uuid,
            config::CONFIG.skip_tls_verification,
        )
        .await
    {
        log::error!(
            "Failed to delete virtual_machine '{virtual_machine_uuid}' of a failed reservation \
             on host '{}': {e}",
            selected_host.address
        );
    }

    let endpoints = get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await;
    let cleaned = match &endpoints {
        Ok(endpoints) => super::delete_virtual_machine_v1_0::cleanup_network(
            endpoints,
            network_uuid,
            vm_address.internal_ip,
            context,
        )
        .await
        .is_ok(),
        Err(_) => false,
    };
    // without the gateways, the address is at least released, so it can be used again
    if !cleaned && address_table::force_delete_address(&vm_address.uuid).is_err() {
        log::error!(
            "Failed to release address '{}' of a failed reservation.",
            vm_address.internal_ip
        );
    }
}

/// Prepares the network of a new virtual_machine on the gateways
///
/// The TAP-device of the virtual_machine and the route towards it are created on the torii of the
/// sakura-host, which runs the virtual_machine later. Both carry the tenant of the network, so the
/// torii can tell this virtual_machine apart from one of another network with the very same
/// address. In a setup with more than one torii, the
/// torii, which is reachable from the outside, additionally gets a route towards the sakura-host,
/// so the virtual_machine can be reached from outside of its host, and the virtual_machines of
/// the network are connected with each other. The floating ip-address of the virtual_machine is
/// not handled here, but by the floating_ip-endpoints.
///
/// # Arguments
/// * `endpoints` - Endpoints of the components, which contains the torii reachable from outside
/// * `selected_host` - Sakura-host, which runs the virtual_machine and its torii
/// * `vm_address` - Reserved address of the virtual_machine with its TAP-device and MAC-address
/// * `encrypted` - Whether the network is encrypted (see `network_encrypted`)
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(())` if the TAP-device and all routes are created
/// * `Err(ErrorResponse)` with an appropriate error on failure
async fn prepare_network(
    endpoints: &Endpoints,
    selected_host: &HostEntry,
    vm_address: &AddressEntry,
    encrypted: bool,
    context: &UserContext,
) -> Result<(), ErrorResponse> {
    let host_torii = torii_of_host(&endpoints.torii, &selected_host.address)?;

    // register the TAP-device, which connects the virtual_machine to the datapath of its torii
    network_interface_clients::register_tap(
        &host_torii,
        &context.token,
        &config::INTERNAL_API_KEY,
        &vm_address.tap_name,
        vm_address.vni,
        Some(vm_address.mac_address.clone()),
        Some(vm_address.internal_ip),
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    // route the traffic for the virtual_machine on its host onto the new TAP-device
    route_clients::create_route(
        &host_torii,
        &context.token,
        &config::INTERNAL_API_KEY,
        &RouteReq {
            dest_ip: vm_address.internal_ip,
            target_iface: vm_address.tap_name.clone(),
            vni: vm_address.vni,
            gateway_ip: None,
            next_hop_ip: None,
            next_hop_mac: None,
            encrypted: false,
        },
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    // the torii are asked for their underlay, which can be another network than the one of their
    // api
    let host_ip = underlay_address(&host_torii, &endpoints.torii, Some(context)).await?;
    let external_torii_ip = edge_underlay_address(&endpoints.torii, Some(context)).await?;

    // in a single-torii setup the torii of the host is the torii, which is reachable from the
    // outside, so the traffic already ends on the TAP-device and no second route is required
    if host_ip != external_torii_ip {
        // route the traffic for the virtual_machine from the outside to the torii of its host.
        // The target-interface is left empty, so the torii uses the interface of its own
        // underlay.
        // The route towards the edge of the network is never encrypted.
        create_overlay_route(
            &endpoints.torii,
            vm_address.internal_ip,
            host_ip,
            vm_address.vni,
            false,
            context,
        )
        .await?;
    }

    // the torii of the host may join the MLS-group of the network now. It does so on its own, as
    // soon as it has an encrypted route of the network, and derives the keys of these routes from
    // the group.
    if encrypted && host_ip != external_torii_ip {
        grant_membership(
            endpoints,
            selected_host,
            host_ip,
            &host_torii,
            vm_address.vni,
            context,
        )
        .await?;
    }

    // the virtual_machines of a network reach each other directly, without a detour over the
    // torii at the edge of the network
    connect_to_virtual_machines_of_network(
        endpoints,
        host_ip,
        external_torii_ip,
        vm_address,
        encrypted,
        context,
    )
    .await?;

    Ok(())
}

/// Connects a new virtual_machine with the virtual_machines, which already exist within the same
/// network
///
/// Every virtual_machine of a network has to reach every other one of that network, so the torii
/// of the new virtual_machine gets a route towards each of the other virtual_machines and the
/// torii of each of those virtual_machines gets a route towards the new one. Two virtual_machines
/// on the same host share the torii of that host, which already routes between their TAP-devices,
/// so they are skipped here.
///
/// The routes between two hosts are encrypted, as long as the network is encrypted and none of
/// them is the edge of the network. The torii derive their keys from the MLS-group of the network, which they join on
/// their own with the grant of hanami. Until the torii of both hosts are in the group and rolled
/// the keys out, the encrypted routes drop the traffic instead of sending it unprotected.
///
/// The address of the sakura-host of a virtual_machine is stored together with its internal
/// address, so the torii, which owns the TAP-device of an older virtual_machine, can be addressed
/// here again.
///
/// # Arguments
/// * `endpoints` - Endpoints of the components, which contains the torii reachable from outside
/// * `new_host_ip` - Underlay-address of the sakura-host, which runs the new virtual_machine
/// * `external_torii_ip` - Address of the torii at the edge of the network
/// * `vm_address` - Reserved address of the new virtual_machine
/// * `encrypted` - Whether the network is encrypted (see `network_encrypted`)
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(())` if the routes between all virtual_machines of the network are created
/// * `Err(ErrorResponse)` with an appropriate error on failure
async fn connect_to_virtual_machines_of_network(
    endpoints: &Endpoints,
    new_host_ip: Ipv4Addr,
    external_torii_ip: Ipv4Addr,
    vm_address: &AddressEntry,
    encrypted: bool,
    context: &UserContext,
) -> Result<(), ErrorResponse> {
    let addresses_of_network = address_table::list_addresses_of_network(&vm_address.network_uuid)
        .map_err(|e| {
        ainari_api::report_internal_error!(
            Some(context),
            "Failed to get the addresses of network '{}' from database: '{e}'",
            vm_address.network_uuid
        );
        ErrorResponse::InternalError("Internal Error".to_string())
    })?;

    // the other virtual_machines of the network together with the underlay-address of their host
    let mut other_addresses = Vec::new();
    for other_address in addresses_of_network {
        // the address of the new virtual_machine is part of the list too
        if other_address.uuid == vm_address.uuid {
            continue;
        }

        // entries of a database, which was created before the host-address was stored with the
        // addresses, can not be connected, because their torii is unknown
        if other_address.host_address.is_empty() {
            log::warn!(
                "Address '{}' has no host-address, so it is not connected to the new one.",
                other_address.uuid
            );
            continue;
        }

        let other_host_ip =
            host_underlay_address(&endpoints.torii, &other_address.host_address, Some(context))
                .await?;
        other_addresses.push((other_address, other_host_ip));
    }

    let new_torii = torii_of_host(&endpoints.torii, &vm_address.host_address)?;

    for (other_address, other_host_ip) in other_addresses {
        // both virtual_machines run on the same host, whose torii already routes between their
        // TAP-devices
        if other_host_ip == new_host_ip {
            continue;
        }

        let other_torii = torii_of_host(&endpoints.torii, &other_address.host_address)?;
        let route_encrypted =
            is_encrypted(encrypted, new_host_ip, other_host_ip, external_torii_ip);

        // from the new virtual_machine to the older one ...
        create_overlay_route(
            &new_torii,
            other_address.internal_ip,
            other_host_ip,
            other_address.vni,
            route_encrypted,
            context,
        )
        .await?;

        // ... and from the older virtual_machine back to the new one
        create_overlay_route(
            &other_torii,
            vm_address.internal_ip,
            new_host_ip,
            vm_address.vni,
            route_encrypted,
            context,
        )
        .await?;
    }

    Ok(())
}

/// Asynchronously checks if the project's current number of meta_virtual_machines is within its quota limit.
///
/// This function performs two main operations:
/// 1. Counts the current number of meta_virtual_machines for the project of the context
/// 2. Retrieves the project's quota from the Miko endpoint and verifies if the quota is exceeded
///
/// # Arguments
///
/// * `context` - A reference to the UserContext containing authentication and user information
///
/// # Returns
///
/// * `Ok(())` - If the quota check passes (project is within its limit)
/// * `Err(ErrorResponse)` - If there's an error during the check or if the quota is exceeded
///
/// # Errors
///
/// This function will return an error in the following cases:
/// - Database error when counting meta_virtual_machines
/// - Network error when communicating with the Miko endpoint
/// - If the project has exceeded its meta_virtual_machine quota limit
async fn check_quota(context: &UserContext) -> Result<(), ErrorResponse> {
    // Get the current number of meta_virtual_machines of the whole project from the database
    // This count is used to compare against the project's quota limit
    let current_number_of_meta_virtual_machines =
        meta_virtual_machine_table::count_meta_virtual_machines_of_project(&context.project_id)
            .map_err(|e| {
                ainari_api::report_internal_error!(
                    Some(context),
                    "Failed to count meta_virtual_machines in database.: {e}"
                );
                ErrorResponse::InternalError("Internal Error".to_string())
            })?;

    // Retrieve the project's quota information from the Miko endpoint
    // The miko_endpoint is configured in the application settings
    let miko_endpoint = &config::CONFIG.miko;
    let quota = get_quota(
        miko_endpoint,
        &context.token,
        &context.project_id,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    // Convert the quota's maximum virtual_machine count to i64 for comparison
    let max_number_of_meta_virtual_machines = quota.max_virtual_machine as i64;

    // Check if the user has already exceeded their quota
    // If exceeded, return a Conflict error response
    if current_number_of_meta_virtual_machines as i64 >= max_number_of_meta_virtual_machines {
        return Err(ErrorResponse::Conflict(
            "Maximum number of meta_virtual_machines exceeded.".to_string(),
        ));
    }

    // If all checks pass, return Ok indicating the quota is not exceeded
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::db_handle;
    use crate::database::meta_virtual_machine_table::MetaVirtualMachineEntry;
    use ainari_common::enums::ProjectRole;
    use chrono::Utc;
    use diesel::prelude::*;
    use serial_test::serial;

    #[test]
    fn test_allocated_disk_size() {
        // only a local root-disk uses disk-space of the host
        assert_eq!(allocated_disk_size(DiskType::Local, 20), 20);
        assert_eq!(allocated_disk_size(DiskType::Volume, 20), 0);
    }

    fn add_meta_virtual_machine(project: &str) -> Uuid {
        let vm_uuid = Uuid::new_v4();
        let mut conn = db_handle::DB_CONN.lock();
        use crate::database::meta_virtual_machine_table::meta_virtual_machines::dsl::*;
        diesel::insert_into(meta_virtual_machines)
            .values(MetaVirtualMachineEntry {
                uuid: vm_uuid,
                name: "vm".to_string(),
                sakura_host_uuid: Uuid::new_v4(),
                proxy_uuid: Uuid::new_v4(),
                owner_id: "test-user".to_string(),
                project_id: project.to_string(),
                created_at: Utc::now(),
                created_by: "test-user".to_string(),
                updated_at: Utc::now(),
                updated_by: "test-user".to_string(),
                number_of_cores: 1,
                memory_size: 512,
                disk_size: 10,
                disk_type: "LOCAL".to_string(),
            })
            .execute(&mut *conn)
            .unwrap();
        vm_uuid
    }

    #[test]
    #[serial]
    fn test_check_predefined_uuid() {
        let project = format!("test-project-{}", Uuid::new_v4());
        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user".to_string(),
            project_id: project.clone(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };
        let own = add_meta_virtual_machine(&project);
        let foreign = add_meta_virtual_machine("other-project");

        // a free UUID can be used
        assert!(check_predefined_uuid(&Uuid::new_v4(), &context).is_ok());
        // an existing virtual_machine blocks its UUID, independent of its project
        for vm in [own, foreign] {
            assert!(matches!(
                check_predefined_uuid(&vm, &context),
                Err(ErrorResponse::Conflict(_))
            ));
        }

        // the UUID of a deleted virtual_machine is free again for every project
        assert!(meta_virtual_machine_table::delete_meta_virtual_machine(&own, &context).is_ok());
        assert!(check_predefined_uuid(&own, &context).is_ok());
        assert!(!meta_virtual_machine_table::meta_virtual_machine_exists(&own).unwrap());

        let mut conn = db_handle::DB_CONN.lock();
        use crate::database::meta_virtual_machine_table::meta_virtual_machines::dsl::*;
        let _ = diesel::delete(meta_virtual_machines.filter(uuid.eq(foreign.to_string())))
            .execute(&mut *conn);
    }
}
