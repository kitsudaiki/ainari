// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use std::net::Ipv4Addr;

use apistos::ApiComponent;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use validator::Validate;

use crate::common_structs::default_vni;

/// Request to create a TAP device and attach a VM to it.
///
/// `vni` places the port into a tenant. Everything the VM behind it sends takes
/// its tenant from this registration and from nowhere else, which is what lets
/// two VMs with the *same address* live on one host.
#[derive(Debug, Deserialize, Serialize, Clone, JsonSchema, ApiComponent, Validate)]
pub struct TapReq {
    pub tap_name: String,
    #[serde(default = "default_vni")]
    pub vni: u32,
    #[serde(default)]
    pub vm_mac: Option<String>,
    #[serde(default)]
    pub vm_ip: Option<Ipv4Addr>,
}

#[derive(Debug, Deserialize, Serialize, Clone, JsonSchema, ApiComponent, Validate)]
pub struct TapResp {
    pub success: bool,
    pub message: String,
    pub tap_name: String,
    pub vni: u32,
}

/// Request to configure an already existing interface.
///
/// Besides the address and the link state this is also where a port is placed
/// into a tenant. `fip_port` marks the interface that faces the outside world:
/// only there does the datapath translate floating IPs, and only there may a
/// floating IP decide which tenant a packet belongs to. Marking a TAP as a
/// floating IP port would let the VM behind it reach every other tenant by
/// addressing a floating IP, so the two settings exclude each other in practice.
#[derive(Debug, Deserialize, Serialize, Clone, JsonSchema, ApiComponent, Validate)]
pub struct IfaceConfigReq {
    pub iface_name: String,
    pub ip_cidr: Option<String>,
    pub up: bool,
    #[serde(default = "default_vni")]
    pub vni: u32,
    #[serde(default)]
    pub fip_port: bool,
}

#[derive(Debug, Deserialize, Serialize, Clone, JsonSchema, ApiComponent, Validate)]
pub struct IfaceConfigResp {
    pub iface_name: String,
    pub ip_cidr: Option<String>,
    pub up: bool,
    pub vni: u32,
    pub fip_port: bool,
}

/// Underlay of a gateway, over which it exchanges the traffic of the virtual machines with the
/// other gateways.
#[derive(Debug, Deserialize, Serialize, Clone, JsonSchema, ApiComponent)]
pub struct UnderlayResp {
    /// Interface of the underlay, as configured
    pub iface_name: String,
    /// Address of the underlay-interface. `None`, if the gateway has no underlay, like the single
    /// gateway of a single-node setup, or the interface has no address yet.
    pub address: Option<Ipv4Addr>,
}
