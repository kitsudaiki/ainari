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

use apistos::ApiComponent;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use uuid::Uuid;
use validator::{Validate, ValidationError};

/// Kind of the root-disk of a virtual_machine.
#[derive(
    Serialize, Deserialize, Debug, Default, Clone, Copy, PartialEq, Eq, JsonSchema, ApiComponent,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiskType {
    /// A file on the local disk of the sakura-host with the disk-size of the vm-type
    #[default]
    Local,
    /// A volume, which is stored by an onsen-host and attached over the network
    Volume,
}

impl DiskType {
    /// Value of the disk-type, like it is stored in the database
    pub fn as_str(&self) -> &'static str {
        match self {
            DiskType::Local => "LOCAL",
            DiskType::Volume => "VOLUME",
        }
    }
}

impl std::fmt::Display for DiskType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for DiskType {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "LOCAL" => Ok(DiskType::Local),
            "VOLUME" => Ok(DiskType::Volume),
            _ => Err(format!("'{value}' is not a valid disk-type")),
        }
    }
}

// unknown fields are rejected, so a client, which still sends the removed `disk_size`, gets an
// error instead of a virtual_machine with the disk-size of the vm-type
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
#[serde(deny_unknown_fields)]
pub struct VirtualMachineCreateReq {
    #[validate(length(min = 4, max = 127))]
    pub name: String,
    /// vm-type, which defines the number of cores, the memory and the size of a local root-disk
    /// of the virtual_machine
    pub vm_type_uuid: Uuid,
    /// Kind of the root-disk. A volume is not given here, but to the create-call of the
    /// sakura-host.
    #[serde(default)]
    pub disk_type: DiskType,
    pub network_uuid: Uuid,
    /// Place the virtual_machine on a host, which is isolated for the project of the user
    #[serde(default)]
    pub isolated_host: bool,
    /// Sakura-host, which has to run the virtual_machine, instead of a randomly selected one.
    /// Only admins are allowed to set it.
    #[serde(default)]
    pub host_uuid: Option<Uuid>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct VirtualMachineInternalCreateReq {
    #[validate(length(min = 4, max = 127))]
    pub name: String,
    pub network_uuid: Uuid,
    pub number_of_cores: i32,
    /// memory of the virtual_machine in bytes
    pub memory_size: i64,
    /// Kind of the root-disk of the virtual_machine
    #[serde(default)]
    pub disk_type: DiskType,
    /// size of the local root-disk of the virtual_machine in GiB, 0 for a volume
    #[validate(range(min = 0))]
    pub disk_size: i64,
    pub internal_ip: Ipv4Addr,
    pub tap_name: String,
    pub mac_address: String,
    /// UUID of the virtual_machine, for example the original one of a backup. Without it, a new
    /// UUID is generated.
    #[serde(default)]
    pub uuid: Option<Uuid>,
}

/// Reservation of a virtual_machine by another component, for example to restore it from a
/// backup. Unlike `VirtualMachineCreateReq` the resources are given directly instead of a vm-type,
/// and the UUID and the addresses can be predefined.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
#[validate(schema(function = "validate_local_disk_size"))]
pub struct VirtualMachineReserveInternalReq {
    /// UUID of the virtual_machine. Without it, a new UUID is generated.
    #[serde(default)]
    pub uuid: Option<Uuid>,
    #[validate(length(min = 4, max = 127))]
    pub name: String,
    pub network_uuid: Uuid,
    #[validate(range(min = 1))]
    pub number_of_cores: i32,
    /// memory of the virtual_machine in MiB
    #[validate(range(min = 1))]
    pub memory_size: i64,
    /// Kind of the root-disk of the virtual_machine
    #[serde(default)]
    pub disk_type: DiskType,
    /// size of the local root-disk of the virtual_machine in GiB, at least 1 for a local disk. It
    /// is ignored for a volume, which doesn't use local disk-space.
    #[validate(range(min = 0))]
    pub disk_size: i64,
    /// internal IP-address within the network. Without it, the next free one is used.
    #[serde(default)]
    pub internal_ip: Option<Ipv4Addr>,
    /// MAC-address of the virtual_machine. Without it, the next free one is used.
    #[serde(default)]
    pub mac_address: Option<String>,
    /// Place the virtual_machine on a host, which is isolated for the project
    #[serde(default)]
    pub isolated_host: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VirtualMachineResp {
    pub uuid: Uuid,
    pub name: String,
    /// Power-state of the virtual_machine: RESERVED, CREATED, RUNNING, STOPPED, RESTORING or ERROR
    pub vm_state: String,
    pub number_of_cores: i32,
    /// memory of the virtual_machine; in bytes from sakura, in MiB from hanami
    pub memory_size: i64,
    /// Kind of the root-disk of the virtual_machine
    pub disk_type: DiskType,
    /// size of the local root-disk of the virtual_machine in GiB, 0 for a volume
    pub disk_size: i64,
    pub image_uuid: Uuid,
    pub network_uuid: Uuid,
    pub internal_ip: Ipv4Addr,
    /// Address of the sakura-host of the virtual_machine, which is a proxy of the torii at the
    /// edge, so it stays the same, when the virtual_machine is moved to another sakura-host.
    /// Empty in the responses of sakura itself.
    pub torii_address: String,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

/// Sakura-host, which runs a virtual_machine.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct VirtualMachineHostResp {
    pub virtual_machine_uuid: Uuid,
    pub host_uuid: Uuid,
    /// Internal address of the sakura-host, where its internal endpoints are reachable
    pub address: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VirtualMachineBasicResp {
    pub uuid: Uuid,
    pub name: String,
    /// Address of the sakura-host of the virtual_machine, like `torii_address`
    pub proxy_address: String,
    pub number_of_cores: i32,
    /// memory of the virtual_machine; in bytes from sakura, in MiB from hanami
    pub memory_size: i64,
    /// Kind of the root-disk of the virtual_machine
    pub disk_type: DiskType,
    /// size of the local root-disk of the virtual_machine in GiB, 0 for a volume
    pub disk_size: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VirtualMachineListResp {
    pub virtual_machines: Vec<VirtualMachineBasicResp>,
}

/// Checks, that a local root-disk has a size. A volume uses no local disk-space, so its
/// disk-size is ignored.
///
/// # Arguments
/// * `request` - The reservation
///
/// # Returns
/// * `Ok(())` if the disk-size fits to the disk-type
/// * `Err(ValidationError)` if a local disk has no size
fn validate_local_disk_size(
    request: &VirtualMachineReserveInternalReq,
) -> Result<(), ValidationError> {
    if request.disk_type == DiskType::Local && request.disk_size < 1 {
        return Err(ValidationError::new("disk_size")
            .with_message("a local disk needs a disk_size of at least 1 GiB".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reserve_internal_disk_size() {
        let request = |disk_type, disk_size| VirtualMachineReserveInternalReq {
            uuid: None,
            name: "virtual-machine".to_string(),
            network_uuid: Uuid::new_v4(),
            number_of_cores: 1,
            memory_size: 1024,
            disk_type,
            disk_size,
            internal_ip: None,
            mac_address: None,
            isolated_host: false,
        };
        assert!(request(DiskType::Local, 10).validate().is_ok());
        assert!(request(DiskType::Local, 0).validate().is_err());
        // a volume uses no local disk-space
        assert!(request(DiskType::Volume, 0).validate().is_ok());
        assert!(request(DiskType::Volume, -1).validate().is_err());
    }

    #[test]
    fn disk_type_roundtrip() {
        for disk_type in [DiskType::Local, DiskType::Volume] {
            // the value in the database and in the api have to be the same
            let json = serde_json::to_string(&disk_type).unwrap();
            assert_eq!(json, format!("\"{}\"", disk_type.as_str()));
            assert_eq!(disk_type.as_str().parse::<DiskType>(), Ok(disk_type));
        }
        assert!("local".parse::<DiskType>().is_err());
        assert_eq!(DiskType::default(), DiskType::Local);
    }

    #[test]
    fn create_req_without_disk_size() {
        let base = serde_json::json!({
            "name": "my-vm",
            "vm_type_uuid": Uuid::new_v4(),
            "network_uuid": Uuid::new_v4(),
        });
        let req: VirtualMachineCreateReq = serde_json::from_value(base.clone()).unwrap();
        assert_eq!(req.disk_type, DiskType::Local);

        let mut with_type = base.clone();
        with_type["disk_type"] = "VOLUME".into();
        let req: VirtualMachineCreateReq = serde_json::from_value(with_type).unwrap();
        assert_eq!(req.disk_type, DiskType::Volume);

        // the disk-size is part of the vm-type now
        let mut with_size = base;
        with_size["disk_size"] = 10.into();
        assert!(serde_json::from_value::<VirtualMachineCreateReq>(with_size).is_err());
    }
}
