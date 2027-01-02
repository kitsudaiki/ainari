# Plan: VPN-as-a-service with WireGuard

This plan adds VPN servers as the first service of the new component Maki. A VPN server is a
managed, preconfigured virtual machine with a WireGuard endpoint in a tenant network, which the
users reach over a floating IP, to access the virtual machines of the network by their internal
addresses.

This plan implements issue #1286 (`gh issue view 1286`).

The plan is written to be worked through without any other context: everything needed is
described here or referenced by its path in this repository.

## Background

### Original request of the human

- New workload type "VPN server" next to the virtual machines.
- It spawns a preconfigured virtual machine with a WireGuard endpoint in it.
- The WireGuard public keys are uploaded beside the ssh-public-keys.
- When the VPN server is created, sakura adds the WireGuard public keys automatically to the VM.
- Like a normal VM, the VPN-VM is in a tenant network.
- The user connects to the WireGuard server over a floating IP and reaches the VMs of the tenant
  network by their internal address, without a floating IP.
- User -> VPN-VM is secured by the WireGuard tunnel. VPN-VM -> other VMs is encrypted by IPsec with
  the MLS key-exchange of izakaya.
- The VPN-VM is not listed as a normal VM. It is its own resource, even though it is a VM in the
  end.
- Later further services like LBaaS and DNSaaS follow. They are managed by a new component
  **Maki**, an abstraction layer between the user and hanami/sakura: the user creates and deletes
  a VPN server at Maki, Maki forwards it internally to hanami.

### Clarifications with the human

| Question                         | Answer                                          | Rejected alternatives                                      |
| -------------------------------- | ----------------------------------------------- | ---------------------------------------------------------- |
| Source of the VPN image          | image built by a script of the repo, uploaded by an admin and marked as system image in ryokan | any user image + WireGuard installed by cloud-init (needs internet, distro-dependent) |
| WireGuard keys of a VPN server   | multiple, can be added and removed later        | fixed at creation, exactly one key                         |
| VPN-VM and target VM on the same host | accepted: the traffic never leaves the host, no IPsec | anti-affinity placement (only best effort)          |
| SSH-access to the VPN-VM         | none, managed appliance                         | optional ssh-key for debugging                             |
| Where the VPN servers are managed | new component Maki: the only public API of the services, forwards to hanami internally | in hanami; hanami for the lifecycle and Maki only for the configuration (one resource split over two APIs) |
| Granularity of the internal API of hanami | coarse: one generic call per action (create, get, update seed files, delete), hanami does the VM work and its rollback | fine-grained calls (reserve, attach, ...), orchestrated and rolled back by Maki |
| Lost managed VMs (host loss)     | lazy check: Maki reads the state from hanami on get/list, a missing VM is `LOST` | background reconciliation (needs a service identity of Maki at hanami) |
| Private key in the seed-image    | seed file as secret reference, sakura reads the payload from omamori | Maki sends the rendered key through hanami to sakura |
| Networks of a managed VM         | exactly one                                     | a list of networks (several NICs)                          |
| Architecture of the VPN image    | amd64 only for now, arm64 is an open point      | system images per purpose and architecture (needs an architecture of hosts and images, KVM can't run another architecture) |

## Progress

Update this list at the end of every step (the human commits it with the step). A new session
checks it, `git log --oneline` and `git status` first, to find out where to continue.

- [x] Step 1: WireGuard public keys in omamori
- [ ] Step 2: quota `max_vpn_server` in miko
- [ ] Step 3: system images in ryokan and omamori
- [ ] Step 4: build script of the VPN image
- [ ] Step 5: sakura: managed VMs with seed files
- [ ] Step 6: sakura: swap of the seed-image
- [ ] Step 7: hanami: `managed_by`, hidden managed VMs
- [ ] Step 8: hanami: internal API of managed VMs
- [ ] Step 9: Maki: crate skeleton and endpoint in miko
- [ ] Step 10: Maki: deployment
- [ ] Step 11: Maki: VPN server API (create, list, get, count, delete)
- [ ] Step 12: Maki: peers and client-config
- [ ] Step 13: Go SDK and ainarictl
- [ ] Step 14: Python SDK
- [ ] Step 15: dashboard
- [ ] Step 16: e2e tests, docs, OpenAPI

## 0. Rules for working on this plan

The general rules (no commits, code style, checks, documentation) are in `CLAUDE.md`. In
addition:

- **Start of a session**: read `CLAUDE.md`, `AI_POLICY.md` and this plan, then the files named in
  the next open step. Work on the branch, which the human has checked out; if it is `develop`,
  ask the human to create a feature branch first (`docs/developer/git_workflow.md`).
- **Steps = commits**: every step is exactly one commit of the human. It ends with all checks
  green and contains the update of the progress list above. Stop after each step with the
  summary, don't start the next one without the go of the human.
- **No staging**: never `git add` or `git mv`, the human stages by hand.
- **Checks** of a step (see section 6): `cargo fmt`, `cargo clippy --all-targets --all-features`
  and `cargo test -p <crate> -- --test-threads=1` for every crate touched in the step.
- **Database**: new tables and columns get migrations for `sqlite` and `mysql`, the matching
  `docs/deployer/database/<component>_db.md` is updated in the same step. Exception: sakura and
  torii only have sqlite-migrations (`src/binaries/sakura/migrations/` without subfolders).
- **Config**: new options are documented in `docs/deployer/config/<component>_config.md` and added
  to `example_configs/ainari/<component>.toml` and `testing/local_stack/configs/<component>.toml`.
  All new options of existing components have defaults, so the operator (`deploy/operator`) is
  only changed in step 10 to add Maki itself.
- **Changelog** (`CHANGELOG.md`, `[Unreleased]`): in every subsection the entries are grouped
  under the top-level bullet `- VPN-as-a-service (#1286):` with indented sub-bullets (4 spaces),
  max line length 100.
- **OpenAPI files** in `docs/user/rest_api/` are only regenerated in step 16
  (`scripts/collect-api-specs.sh`, needs a running stack; otherwise list them as "to regenerate").
- **Breaking changes are fine** (public-key-, quota- and image-structs). No conversion of existing
  data is needed.
- **Decisions** in section 2 were made with the human and are not changed without asking.

## 1. How it works today

### Virtual machines (hanami + sakura)

- **Reservation** (`src/binaries/hanami/src/api/http_endpoints/virtual_machine/reserve_virtual_machine_v1_0.rs`):
  `reserve_virtual_machine` builds a `ReserveRequest` from the vm-type and calls `reserve()`,
  which is shared with the internal reservation of isekai
  (`reserve_virtual_machine_internal_v1_0.rs`):
    - `check_quota` (`max_virtual_machine` of miko against `count_meta_virtual_machines_of_project`)
    - `select_host` allocates cores, memory and disk atomically in `host_table`
    - `prepare_selected_host` reserves the address (`address_table::reserve_predefined_address`)
      and calls `finish_reservation`:
        - `prepare_network`: TAP + local route on the torii of the host, overlay route on the edge,
          `grant_membership` (MLS-grant at izakaya) for encrypted networks and
          `connect_to_virtual_machines_of_network` (encrypted overlay routes between the hosts)
        - `virtual_machine_clients::create_virtual_machine` -> sakura
          `POST /v1alpha/virtual_machine/internal` (`reserve_virtual_machine_internal_v1_0.rs`)
        - `proxy_clients::create_proxy` on the edge torii: the user reaches the sakura-host of the
          VM over this proxy (`torii_address` of the response)
    - `meta_virtual_machine_table::add_new_meta_virtual_machine`
    - on failure: `rollback_reservation`
- **Creation** (`src/binaries/sakura/src/api/http_endpoints/virtual_machine/create_virtual_machine_v1_0.rs`):
  the user calls sakura over the proxy with image, `public_key_uuid` and volume; sakura stores them
  and queues the task `CloudHypervisorVirtualMachineCreate`
  (`src/binaries/sakura/src/core/processing/tasks.rs`).
- **Task** (`src/binaries/sakura/src/core/virtual_machine/cloud_hypervisor/create_ch_virtual_machine.rs`):
  `create_and_boot_vm` reads the ssh-key from omamori (`ainari_clients::public_key::get_public_key`),
  downloads and decrypts the image (`download_image`: ryokan `get_image`, onsen `download_file`,
  omamori `get_secret_payload`), builds the cloud-init seed-image (`create_seed_file` with
  `cloud-localds`: network-config with `<ip>/24` and gateway `.1`, user-data with the ssh-key,
  meta-data with `instance_id`), and boots the VM (`build_vm_config`: root-disk + read-only
  seed-image, both without device-id).
- **Seed-image** `<vm_dir>/seed.iso` is copied by the migrations
  (`cloud_hypervisor/migration/import.rs`, `live.rs`) and reused at each start
  (`start_ch_virtual_machine.rs`, `restart_after_host_restart.rs`).
- **Deletion** (`src/binaries/hanami/src/api/http_endpoints/virtual_machine/delete_virtual_machine_v1_0.rs`):
  detaches the floating IP, deletes on sakura, `cleanup_network` (routes, MLS-group), proxy, meta
  entry; `core/delete_watcher.rs` releases the host-resources, when sakura is done.
- **User endpoints of sakura** (start, stop, reboot, snapshot, create, tasks) are reached over the
  proxy of any VM of the host: sakura itself has to check, which VM is addressed.

### Tables and users of `meta_virtual_machines` (hanami)

- `src/binaries/hanami/src/database/meta_virtual_machine_table.rs`: uuid, name, host, `proxy_uuid`,
  owner, project, resources, `disk_type`.
- Users of the table: `virtual_machine/*` endpoints, `project/*` (export, import, resource count),
  `sakura_host/register_host_internal_v1_0.rs` (`delete_missing_meta_virtual_machines_of_host`),
  `core/floating_ip.rs`, `core/network_filter.rs`, `core/migration/job.rs`.
- Users of `proxy_uuid`: `virtual_machine/{get,list,delete,reserve,migrate}`,
  `project/import_project_internal_v1_0.rs`, `proxy/get_proxy_v1_0.rs`, `core/migration/job.rs`.

### A component on top of hanami: isekai

- isekai already drives VMs over internal endpoints of hanami
  (`src/binaries/isekai/src/core/restore/restore_virtual_machine.rs`):
  `reserve_virtual_machine_internal`, `get_virtual_machine_host` (`.../{uuid}/host/internal`), then
  sakura directly. It deletes over the user endpoint (`delete_virtual_machine_in_hanami`).
- Crate layout, config and server setup of a component with its own database:
  `src/binaries/isekai/` (`config.rs`, `main.rs`, `api/`, `database/`, `migrations/{sqlite,mysql}`).
- All places of a component in the repo: `git grep -il isekai -- ':!src/binaries/isekai'
  ':!docs/user/rest_api'` (workspace, Dockerfiles, operator, zarf, docker-compose, scripts, local
  stack, kind, vagrant, CI, docs, SDKs, dashboard).
- **Endpoint discovery**: miko returns the addresses of all components
  (`ainari_api_structs/src/endpoints_structs.rs` `EndpontsResp`,
  `miko/.../endpoints/get_endpoints_v1_0.rs`, `ainari_common/src/config.rs`,
  `ainari_clients/src/endpoints.rs`). The SDKs and the dashboard read the addresses from there.
- **Project deletion**: miko asks hanami, ryokan and omamori for the resources of a project
  (`miko/src/core/project_handling.rs`, `list_resources_of_project`,
  `GET /v1alpha/project/{id}/resource_count/internal`).
- **Auth**: internal endpoints (path suffix `internal`) need the internal API-key and the token of
  the user, and are only reachable over the internal port (`ainari_api/src/auth_middleware.rs`).
  Free ports for Maki: public `11427`, internal `10427`.

### Network and encryption

- Tenant networks have a user-given `/24` subnet and `disable_encryption`
  (`src/libs/rust/ainari_api_structs/src/network_structs.rs`).
- Between VMs of a network on **different hosts** the torii encrypt with IPsec. The keys are derived
  from the MLS-group of the network, which izakaya coordinates
  (`docs/developer/sequence_diagrams/network_crypto_key_exchange.md`,
  `src/binaries/hanami/src/core/mls.rs`, `is_encrypted`). Routes from and to the edge torii are
  never encrypted, traffic on the same host never leaves it.
- **Floating IP** (`src/binaries/hanami/src/core/floating_ip.rs`): 1:1 DNAT/SNAT of all ports on
  the edge torii (`docs/deployer/installation/network_overview.md`).
- **Source check**: the torii only accepts packets from a TAP with the address of the VM as source
  (`src/binaries/torii/src/core/utils.rs`, rule "from VM iif TAP"). So the VPN-VM has to masquerade
  the traffic of the clients to its own internal address.
- **Packet filters** are stateless include-lists; empty lists allow everything
  (`docs/user/cli_sdk/cli_sdk_docu.md`, section network filter).

### Keys and images

- **Public keys** (omamori): table `public_keys` (`src/binaries/omamori/src/database/public_key_table.rs`),
  endpoints in `src/binaries/omamori/src/api/http_endpoints/public_key/`, structs in
  `src/libs/rust/ainari_api_structs/src/public_key_structs.rs`. Only ssh-keys are accepted
  (`ainari_common::functions::is_valid_ssh_public_key`), the fingerprint is calculated by the
  server (`create_ssh_key_fingerprint`).
- **Secrets** (omamori): `generate_secret_internal` creates a random 256-bit key, base64-encoded
  (`core/simple_crypto.rs`, `generate_256bit_key_base64`), owned by a resource (`owned_by`,
  `resource_uuid`). This format is directly a valid WireGuard private key (wg clamps it itself).
  The public key can be calculated with `x25519-dalek`, which is already in `Cargo.lock`.
- **Images** (ryokan): project-scoped (`src/binaries/ryokan/src/database/image_table.rs`,
  `get_image` filters by project for non-admins). Each image has a secret in omamori, with which it
  is encrypted in the onsen. Onsen (`download_file_internal`) doesn't check the project.

### Quotas (miko)

- `src/binaries/miko/src/database/quota_table.rs` (`max_virtual_machine`, `max_floating_ip`, ...).
  All places of a quota field: `grep -rln max_floating_ip src docs testing` (miko endpoints and
  migrations, `quota_structs.rs`, `exports.rs`, isekai `restore/plan.rs`, Go/Python SDK,
  ainarictl `quota.go`, dashboard `types.ts`, `quota_overview.vue`, `quota_update_modal.vue`,
  `overview.vue`, e2e `suites/auth.py`).

## 2. Design

### Decisions (agreed with the human)

- The VPN image is built by a script of the repo, uploaded by an admin and marked as system image
  for the purpose `VPN_SERVER` in ryokan. Every project can use a system image, but only for its
  purpose.
- A VPN server has a list of WireGuard keys (peers), which can be changed later.
- Traffic between the VPN-VM and a VM on the same host is not IPsec-encrypted (it never leaves the
  host). This is documented.
- No ssh-key and no login on the VPN-VM.
- **Maki** is the only public API of the services (VPN now, LBaaS and DNSaaS later). It holds the
  service data and logic and forwards the VM work to hanami internally.
- hanami offers a coarse, **generic internal API of managed VMs**: it knows nothing about VPN, LB or
  DNS. A new service needs no change of hanami and sakura, only a new module in Maki and an image.
- Lost managed VMs are detected lazily by Maki on get/list (state `LOST`), no background job.
- The content of a seed file can be a secret reference, which sakura resolves at omamori.
- A managed VM has exactly one network.
- The VPN image is amd64 only. Ryokan images and hanami hosts have no architecture, so VPN servers
  need amd64 hosts. This is documented, arm64 is an open point.

### Responsibilities

| Component | Role |
| --------- | ---- |
| Maki      | public API `/vpn_server`, validation (network encrypted, key type, tunnel subnet), quota `max_vpn_server`, server key pair, tables `vpn_servers` + `vpn_server_peers`, rendering of the seed files, client config |
| hanami    | managed VMs: reservation without proxy, network, MLS, floating IP, creation on sakura, deletion, rollback; hides managed VMs from all user endpoints |
| sakura    | managed workload: seed-image from cloud-init files + the given seed files, secret references resolved at omamori, swap of the seed-image in the running VM; rejects user endpoints for managed VMs |
| omamori   | WireGuard public keys, secrets (server key, system-image secret) |
| ryokan    | system images |
| miko      | quota, endpoint of Maki, resource count of Maki at project deletion |

### Further decisions of this plan

| Topic                     | Decision |
| ------------------------- | -------- |
| Marking of managed VMs    | `managed_by` (e.g. `maki`) in hanami and sakura, `NULL` for normal VMs. The service type is only known by Maki. |
| Hiding                    | All user-facing VM-endpoints of hanami (list, get, count, delete, migrate), the generic floating IP attach/detach and the network filters only see normal VMs; a managed VM is `404` there. Internal jobs (migration, host-restore) see both. The project export of hanami skips managed VMs. |
| Proxy                     | A managed VM gets no proxy on the edge torii (`proxy_uuid` = nil UUID). All users of `proxy_uuid` skip the nil UUID. |
| Sakura user endpoints     | Sakura rejects every user-facing endpoint (start, stop, reboot, snapshot, create, tasks of it) for a managed VM with `404`, because they are reachable over the proxy of any other VM of the host. |
| Quota                     | New quota `max_vpn_server` in miko, checked by Maki against its own rows. Managed VMs don't count into `max_virtual_machine`. The host-resources are allocated like for a VM. |
| Size of the VPN-VM        | Maki config `[vpn]`: `number_of_cores` (1), `memory_size` (512 MiB), `disk_size` (4 GiB), passed to hanami, always `disk_type = LOCAL`. |
| Network                   | The network has to be encrypted (`disable_encryption = false`), otherwise `400` (checked by Maki). |
| Floating IP               | Required at creation (`floating_ip_uuid`, unattached, of the project). hanami attaches it in the managed-VM-creation and detaches it at the deletion. It stays allocated in the project. |
| Server key pair           | Maki generates a secret in omamori (`owned_by = "vpn_server"`, `resource_uuid` = VPN server), calculates the public key with `x25519-dalek` and stores it in `vpn_servers.server_public_key`. The seed file `ainari-vpn/private.key` references the secret. The secret is deleted with the VPN server. |
| Seed files                | `SeedFile {path, content: Option<String>, secret_uuid: Option<Uuid>}`, exactly one of both. Paths are relative, without `..`, and not `user-data`, `meta-data`, `network-config`; max 64 KiB in total. Sakura stores them (only references, no secret payloads) in `virtual_machines.seed_files`. |
| Tunnel addresses          | `tunnel_subnet` of the request, default from the config (`10.254.0.0/24`), prefix `/24` to `/28`, must not overlap the subnet of the network. The server gets the first usable address, every peer the next free one, stored in `vpn_server_peers.tunnel_ip`. |
| Port                      | UDP `listen_port` from the config of Maki (51820), the same for all VPN servers. |
| WireGuard public keys     | `public_keys.key_type` in omamori: `SSH` (default) or `WIREGUARD`. A WireGuard key is base64 of exactly 32 bytes. Its fingerprint is the key itself (WireGuard tools show peers by their public key). Sakura rejects a WireGuard key as ssh-key of a VM, Maki rejects an ssh-key as peer. |
| Config into the VM        | The seed-image contains the cloud-init files (user-data without ssh-key) and the seed files: `ainari-vpn/wg0.conf` (without `PrivateKey`), `ainari-vpn/private.key`, `ainari-vpn/vpn.env`. Sakura builds it with `genisoimage` directly (what `cloud-localds` does internally). The seed-image file gets mode `0600`. |
| Peer changes              | Maki sends the complete new seed files to hanami, hanami forwards them to sakura (synchronous internal requests). Sakura rebuilds the seed-image and swaps the disk in the running VM (cloud-hypervisor `vm.remove-device` + `vm.add-disk`, device-id `seed`). A udev-rule in the image runs `ainari-vpn-apply`, which calls `wg syncconf`. If the client crate has no hotplug-calls or the swap fails, sakura reboots the VM instead (see step 6). |
| Routing in the VPN-VM     | `net.ipv4.ip_forward = 1`, nftables: input on `eth0` only UDP `listen_port` + established, forward only `wg0` -> subnet of the network and back (established), masquerade of the tunnel subnet to the address of `eth0`. No full tunnel: clients can't reach the internet over the VPN-VM. |
| MTU                       | `wg0` MTU 1420, the client-config template uses the same. |
| Client config             | Maki returns a template per peer (`[Interface]` with `Address = <tunnel_ip>/32` and a placeholder for the private key, `[Peer]` with server public key, `Endpoint = <floating-ip>:<port>`, `AllowedIPs = <subnet of the network>`, `PersistentKeepalive = 25`). The private key of the client never reaches the backend. |
| State                     | `vpn_servers.status` in Maki: `CREATING`, `ACTIVE`, `DELETING`. The `state` of the response is `CREATING`/`DELETING` from Maki, for `ACTIVE` the `vm_state` of sakura (over hanami), or `LOST`, if hanami answers `404`. |
| Consistency Maki/hanami   | Maki chooses the UUID, writes its row with `CREATING` first, then calls hanami. On failure it deletes at hanami (`404` = done), deletes the secret and the rows. A VPN server can be deleted in every state, so leftovers of a crash are removed by the user. |
| Project deletion          | Maki offers `GET /v1alpha/project/{id}/resource_count/internal` (`vpn_server`), miko asks it too. hanami counts `managed_virtual_machine` as well, so a project is never deleted with leftovers. |
| Deletion of a WireGuard key in omamori | omamori doesn't know its users. Deleting a key doesn't remove the peer, until the peer is removed from the VPN server. The peer removal is the way to revoke access (documented). |

### Non-goals

- Backup and restore of VPN servers by isekai (the export of hanami skips managed VMs).
- Start, stop and reboot of VPN servers by the user (recreate instead, see open points).
- Background reconciliation between Maki and hanami.
- Full-tunnel VPN (internet over the VPN-VM), DNS for the clients.
- IPv6.
- LBaaS and DNSaaS themselves (only the generic base for them).

### Database of Maki

- New table `vpn_servers`:

    | Column              | Type          | Content |
    | ------------------- | ------------- | ------- |
    | `uuid`              | VARCHAR(40) PK | uuid of the VPN server = uuid of its managed VM |
    | `name`              | VARCHAR(256)  | |
    | `status`            | VARCHAR(16)   | `CREATING`, `ACTIVE`, `DELETING` |
    | `network_uuid`      | VARCHAR(40)   | |
    | `floating_ip_uuid`  | VARCHAR(40)   | |
    | `tunnel_subnet`     | VARCHAR(32)   | e.g. `10.254.0.0/24` |
    | `listen_port`       | INTEGER       | |
    | `server_public_key` | VARCHAR(64)   | base64 |
    | `server_secret_uuid`| VARCHAR(40)   | secret in omamori |
    | `owner_id`, `project_id`, `created_*`, `updated_*` | | like the other tables |

- New table `vpn_server_peers`: `uuid` PK, `vpn_server_uuid`, `public_key_uuid`, `tunnel_ip`,
  `owner_id`, `project_id`, `created_*`; unique (`vpn_server_uuid`, `public_key_uuid`) and
  (`vpn_server_uuid`, `tunnel_ip`).

### Database of hanami

- `meta_virtual_machines.managed_by VARCHAR(32) NULL`

### Database of sakura

- `virtual_machines.managed_by TEXT NULL`
- `virtual_machines.seed_files TEXT NULL`: JSON of `Vec<SeedFile>`, so the seed-image can be
  rebuilt. `public_key_uuid` of a managed VM is the nil UUID.

### Database of omamori, ryokan, miko

- omamori: `public_keys.key_type VARCHAR(16) NOT NULL DEFAULT 'SSH'`, `secrets.is_system BOOLEAN NOT
  NULL DEFAULT FALSE`
- ryokan: `images.system_purpose VARCHAR(32) NULL` (only `VPN_SERVER` for now)
- miko: `quotas.max_vpn_server INTEGER NOT NULL DEFAULT 1` (like `2026-12-18-000001_add_volumes_to_quotas`)

### REST-API of Maki (public port)

| Method + path                                         | Content |
| ----------------------------------------------------- | ------- |
| `POST /v1alpha/vpn_server`                             | `VpnServerCreateReq {name, network_uuid, floating_ip_uuid, public_key_uuids: Vec<Uuid>, tunnel_subnet: Option<String>}` -> `201 VpnServerResp` |
| `GET /v1alpha/vpn_server`                              | `VpnServerListResp` of the project |
| `GET /v1alpha/vpn_server/count`                        | count, like `virtual_machine/count` |
| `GET /v1alpha/vpn_server/{uuid}`                       | `VpnServerResp` with the state |
| `DELETE /v1alpha/vpn_server/{uuid}`                    | deletes the managed VM, peers, secret |
| `POST /v1alpha/vpn_server/{uuid}/peer`                 | `VpnServerPeerReq {public_key_uuid}` -> `201 VpnServerResp` |
| `DELETE /v1alpha/vpn_server/{uuid}/peer/{public_key_uuid}` | removes the peer -> `200 VpnServerResp` |
| `GET /v1alpha/vpn_server/{uuid}/client_config/{public_key_uuid}` | `VpnClientConfigResp {config: String}` |

- `VpnServerResp`: `uuid`, `name`, `state`, `network_uuid`, `internal_ip`, `floating_ip`,
  `listen_port`, `server_public_key`, `tunnel_subnet`, `peers: [{public_key_uuid, tunnel_ip}]`,
  `created_*`, `updated_*`.
- Structs in a new `src/libs/rust/ainari_api_structs/src/vpn_server_structs.rs`.
- Errors: `400` invalid input / unencrypted network / wrong key-type / overlapping tunnel subnet /
  tunnel subnet full, `404` unknown network, floating IP, key or server, `409` quota, floating IP
  attached, no system image for `VPN_SERVER`, no host with enough resources, peer already present.
- Internal: `GET /v1alpha/project/{id}/resource_count/internal`.

### Internal endpoints of the other components

| Component | Method + path                                           | Content |
| --------- | ------------------------------------------------------- | ------- |
| hanami    | `POST /v1alpha/managed_virtual_machine/internal`         | `ManagedVirtualMachineCreateInternalReq {uuid, name, managed_by, network_uuid, number_of_cores, memory_size, disk_size, image_uuid, floating_ip_uuid: Option, seed_files}`: reserve (no proxy, no VM quota), attach floating IP, create on sakura, rollback on failure -> `201 ManagedVirtualMachineInternalResp` |
| hanami    | `GET /v1alpha/managed_virtual_machine/{uuid}/internal`   | `ManagedVirtualMachineInternalResp {uuid, managed_by, state, network_uuid, internal_ip, floating_ip}`, state from sakura |
| hanami    | `PUT /v1alpha/managed_virtual_machine/{uuid}/seed_files/internal` | `{seed_files}`, forwarded to sakura -> `204` |
| hanami    | `DELETE /v1alpha/managed_virtual_machine/{uuid}/internal` | detach floating IP, delete like a normal VM -> `200`, unknown `404` |
| sakura    | `POST /v1alpha/virtual_machine/{uuid}/managed/internal`  | `ManagedVirtualMachineCreateInternalReq {managed_by, image_uuid, seed_files}` on a reserved VM: marks it, stores the files and queues the create-task -> `201 TaskResp` |
| sakura    | `PUT /v1alpha/virtual_machine/{uuid}/seed_files/internal` | `{seed_files}`: rebuilds the seed-image and swaps it -> `204` |
| ryokan    | `GET /v1alpha/image/system/{purpose}/internal`           | the `READY` system image of the purpose, for every project -> `ImageInternalResp` or `404` |
| ryokan    | `PUT /v1alpha/image/{uuid}/system/admin` (admin, public port) | `{system_purpose: Option<String>}`: marks or unmarks; at most one image per purpose, the old one is unmarked |
| omamori   | `PUT /v1alpha/secret/{uuid}/system/internal`             | sets `is_system` of the secret of a system image (called by ryokan) |
| omamori   | `GET /v1alpha/secret/{uuid}/payload/internal`            | payload of a secret of the project or of a system secret, only with internal API-key |

- `VirtualMachineInternalCreateReq` of sakura is not changed; sakura sets `managed_by` with the
  managed-create-call, which is only reachable with the internal API-key.
- `ImageInternalResp` gets `system_purpose`. Sakura rejects a system image in the normal
  create-endpoint with `400`.
- Sakura switches `download_image` to the internal payload endpoint, so system images of another
  project can be decrypted. The secret references of the seed files are resolved the same way.
- The structs of the managed VMs are in a new
  `src/libs/rust/ainari_api_structs/src/managed_virtual_machine_structs.rs`.

### Config of Maki

- Like `example_configs/ainari/isekai.toml` (api with public port `11427` and internal port
  `10427`, database, miko endpoint, internal API-key, logging), plus:

```toml
[vpn]
number_of_cores = 1
memory_size = 512          # MiB
disk_size = 4              # GiB
listen_port = 51820
default_tunnel_subnet = "10.254.0.0/24"
```

- `[vpn]` with defaults (`#[serde(default)]`), the section itself is optional.
- miko config: endpoint `maki` (`ainari_common/src/config.rs`, `#[serde(default)]`, like isekai).

### VPN image

- Script `scripts/build_vpn_image.sh`: Debian 13 generic cloud image for amd64 +
  `virt-customize` (libguestfs), only amd64 (see decisions):
    - pinned base image: variables at the top of the script with the URL of a dated release
      (`https://cloud.debian.org/images/cloud/trixie/<date>/debian-13-genericcloud-amd64-<date>.qcow2`,
      the newest one at the time of step 4) and its SHA512 (from `SHA512SUMS` of the same
      directory), overridable by `AINARI_VPN_BASE_IMAGE_URL` and `AINARI_VPN_BASE_IMAGE_SHA512`
    - the download is checked with `sha512sum -c`, the script stops on a mismatch
    - packages `wireguard-tools`, `nftables`
    - `/usr/local/sbin/ainari-vpn-apply`: mounts the seed-image (`/dev/disk/by-label/cidata`,
      read-only), writes `/etc/wireguard/wg0.conf` (mode `0600`) from `ainari-vpn/wg0.conf` with
      `PrivateKey = <content of ainari-vpn/private.key>` inserted into `[Interface]`, reads
      `vpn.env` (`TENANT_SUBNET`, `TUNNEL_SUBNET`, `LISTEN_PORT`), writes `/etc/nftables.conf`,
      loads it, starts `wg-quick@wg0` at the first call, `wg syncconf wg0 <(wg-quick strip wg0)` at
      every further call, unmounts
    - `ainari-vpn.service` (oneshot, after `cloud-init.target` and `network-online.target`) runs it
      at every boot
    - udev-rule `99-ainari-vpn.rules`: `ACTION=="add", ENV{ID_FS_LABEL}=="cidata",
      RUN+="/usr/bin/systemctl start --no-block ainari-vpn-reload.service"`
    - `sysctl.d/99-ainari-vpn.conf`: `net.ipv4.ip_forward = 1`
    - ssh disabled (`systemctl disable ssh`), no password, `cloud-init clean`
- Output: `ainari-vpn-<version>-amd64.qcow2`; upload with `ainarictl image create`, mark with
  `ainarictl image set-system <uuid> VPN_SERVER`.
- Doc: `docs/deployer/installation/vpn_image.md` (build, upload, mark, update of the image and of
  the pinned base image, limitation to amd64 hosts).

### Flow of the creation

```mermaid
sequenceDiagram
    participant U as user
    participant M as maki
    participant H as hanami
    participant R as ryokan
    participant O as omamori
    participant S as sakura
    participant T as torii

    U->>M: POST /vpn_server
    M->>M: quota max_vpn_server, tunnel subnet
    M->>H: GET network, GET floating IP (encrypted, unattached)
    M->>O: GET public keys (internal), key_type WIREGUARD
    M->>R: GET /image/system/VPN_SERVER/internal
    M->>O: generate secret (owned_by vpn_server)
    M->>M: public key with x25519-dalek, rows (CREATING) + peers
    M->>H: POST /managed_virtual_machine/internal (seed files)
    H->>H: reserve() without proxy and VM quota
    H->>T: TAP, routes, MLS-grant (existing prepare_network)
    H->>S: POST /virtual_machine/internal (reservation)
    H->>T: attach floating IP
    H->>S: POST /virtual_machine/{uuid}/managed/internal
    S->>O: payload of the secret references
    S->>S: task: image, seed-image, boot
    H-->>M: 201 managed VM
    M->>M: status ACTIVE
    M-->>U: 201 VpnServerResp
```

- Rollback in hanami in reverse order (detach floating IP, shared deletion of the VM). Rollback in
  Maki: `DELETE` at hanami, delete the secret, delete the rows.

## 3. Steps

### Step 1: WireGuard public keys in omamori

- migration sqlite + mysql: `public_keys.key_type`; `docs/deployer/database/omamori_db.md`
- `ainari_common::functions`: `is_valid_wireguard_public_key` (base64, 32 bytes), unit-tests
- `public_key_structs.rs`: `PublicKeyType` enum (`SSH`, `WIREGUARD`, serde `SCREAMING_SNAKE_CASE`),
  `key_type` in `PublicKeyUploadReq` (`#[serde(default)]` = `SSH`), `PublicKeyResp`,
  `PublicKeyBasicResp`, `PublicKeyInternalResp`
- `upload_public_key_v1_0.rs`: validation and fingerprint per type; `list_public_key_v1_0.rs`:
  optional query `key_type`
- omamori project export/import (`project/export_project_internal_v1_0.rs`, `import_...`,
  `ainari_api_structs/src/exports.rs`) with `key_type`
- sakura `create_virtual_machine_v1_0.rs`: reject a key with `key_type != SSH` (`400`)
- Done when: unit-tests of the validation and of the table, `cargo test -p omamori -p sakura -p
  ainari_common`

### Step 2: quota `max_vpn_server` in miko

- migration sqlite + mysql, `quota_table.rs`, `quota_structs.rs`, all quota endpoints, project
  list/import, `exports.rs`, isekai `restore/plan.rs`; `docs/deployer/database/miko_db.md`
- Go SDK `quota.go`, ainarictl `quota.go`, Python SDK `quota.py`, dashboard `types.ts` and the
  quota-views are done in their steps 13 to 15
- Done when: `cargo test -p miko -p isekai`

### Step 3: system images in ryokan and omamori

- ryokan: migration `images.system_purpose`, `image_table.rs`
  (`get_system_image(purpose)`, `set_system_purpose`), endpoints
  `PUT /image/{uuid}/system/admin` and `GET /image/system/{purpose}/internal`; `system_purpose` in
  `ImageResp` and `ImageInternalResp`; `docs/deployer/database/ryokan_db.md`
- omamori: migration `secrets.is_system`, `PUT /secret/{uuid}/system/internal`,
  `GET /secret/{uuid}/payload/internal`; `docs/deployer/database/omamori_db.md`
- `ainari_clients`: `image::get_system_image`, `image::set_system_image`,
  `secret::set_secret_system`, `secret::get_secret_payload_internal`
- sakura `download_image`: use `get_secret_payload_internal`; normal create rejects system images
- Done when: unit-tests of the tables and the access of another project, `cargo test -p ryokan -p
  omamori -p sakura -p ainari_clients`

### Step 4: build script of the VPN image

- `scripts/build_vpn_image.sh` and the files of the image in `scripts/vpn_image/`
  (`ainari-vpn-apply`, units, udev-rule, sysctl); `docs/developer/scripts.md`,
  `docs/deployer/installation/vpn_image.md`, nav in `zensical.toml`
- `ainari-vpn-apply` is a POSIX-shell-script with `shellcheck` clean
- pinned base image with SHA512-check; `vpn_image.md` describes, how to update URL and hash
- Done when: the image boots in a local cloud-hypervisor with a hand-made seed-image (example
  `wg0.conf`/`private.key`/`vpn.env` in `scripts/vpn_image/example_seed/`), `wg show` lists the
  peer, a second seed-image, attached with `ch-remote remove-device` / `add-disk`, changes the
  peers without reboot

### Step 5: sakura: managed VMs with seed files

- migration (sqlite only): `managed_by`, `seed_files`; `docs/deployer/database/sakura_db.md`
- `managed_virtual_machine_structs.rs`: `SeedFile` with validation (path rules, exactly one of
  `content`/`secret_uuid`, total size), `ManagedVirtualMachineCreateInternalReq` of sakura
- `virtual_machine_table.rs`: `managed_by`, `set_seed_files`, getters
- `POST /virtual_machine/{uuid}/managed/internal` (`create_managed_virtual_machine_internal_v1_0.rs`):
  like `create_virtual_machine`, but with the image of the request (system image allowed), nil
  `public_key_uuid`, stores `managed_by` and `seed_files`, queues the normal create-task
- `create_ch_virtual_machine.rs`:
    - no ssh-key for managed VMs
    - `create_managed_seed_file`: network-config + meta-data like today, user-data without
      `ssh_authorized_keys`, the seed files (secret references resolved with
      `get_secret_payload_internal`); `genisoimage -output seed.iso -volid cidata -joliet -rock
      ...`; mode `0600`
    - `build_vm_config`: device-id `seed` for the seed-disk of managed VMs
- all user-facing endpoints of `virtual_machine/` and `task/` return `404` for managed VMs
  (one helper, e.g. `reject_managed_workload`, in `http_endpoints/virtual_machine/mod.rs`)
- check, that `genisoimage` is in both sakura-images (`dockerfiles/debian_based/Dockerfile_services`:
  `cloud-image-utils` depends on it; `dockerfiles/nix_based/nix/packages.nix`: add `pkgs.cdrkit`,
  if `cloud-utils` doesn't bring it)
- Done when: unit-tests of the seed-file validation, of the seed-content (files, resolved secret, no
  ssh-key) and of the rejection, `cargo test -p sakura -p ainari_api_structs`

### Step 6: sakura: swap of the seed-image

- `PUT /virtual_machine/{uuid}/seed_files/internal`: stores the files, rebuilds the seed-image into
  a new file, swaps the disk (`vm.remove-device` `seed`, `vm.add-disk` with id `seed`), replaces
  the old file afterwards. If `cloud-hypervisor-client` 0.6.0 has no calls for this (check its api
  first), use `put_vm_remove_device`/`put_vm_add_disk` of a newer version or fall back to a reboot
  (`reboot_ch_virtual_machine.rs`). A stopped VM only gets the new file.
- migration: the swapped disk has the same path, so `migration/import.rs` and `live.rs` need no
  change; check it with a live migration in step 12
- `ainari_clients`: `managed_virtual_machine::update_seed_files_in_sakura`
- Done when: unit-tests, `cargo test -p sakura -p ainari_clients`; the swap with the image of step
  4 on a local sakura changes the peers without reboot

### Step 7: hanami: `managed_by`, hidden managed VMs

- migration sqlite + mysql: `meta_virtual_machines.managed_by`; `docs/deployer/database/hanami_db.md`
- `meta_virtual_machine_table.rs`: the functions of the user endpoints only return normal VMs
  (`get_meta_virtual_machine`, `list_meta_virtual_machines`, `count_meta_virtual_machines`,
  `count_meta_virtual_machines_of_project`); own functions for managed VMs; internal jobs see both
- `virtual_machine/*`, `core/floating_ip.rs` (attach/detach of the users), `core/network_filter.rs`,
  `project/get_project_resource_count_internal_v1_0.rs` (own count `managed_virtual_machine`),
  `project/export_project_internal_v1_0.rs` (skip managed VMs)
- nil `proxy_uuid`: `get`, `list`, `delete`, `migrate`, `core/migration/job.rs`,
  `proxy/get_proxy_v1_0.rs`, `project/import_project_internal_v1_0.rs`
- `reserve()`: `ReserveRequest.managed_by`; no proxy and no `check_quota` for managed VMs
- Done when: unit-tests of the table-functions with both kinds, `cargo test -p hanami`

### Step 8: hanami: internal API of managed VMs

- `managed_virtual_machine_structs.rs`: create-request, response and seed-files-request of hanami
- `delete_virtual_machine_v1_0.rs`: move the deletion into a shared function of `core/`, which the
  user deletion, the managed deletion and the rollback use
- `core/floating_ip.rs`: attach/detach functions, which the managed VMs use without the user check
- endpoints in `api/http_endpoints/managed_virtual_machine/` (`create`, `get`, `update_seed_files`,
  `delete`), routes in `api/routes/v1alpha.rs`
- `ainari_clients`: `managed_virtual_machine.rs` (create, get, update seed files, delete at hanami;
  create at sakura)
- Done when: unit-tests (rollback order, validation), `cargo test -p hanami -p ainari_clients`

### Step 9: Maki: crate skeleton and endpoint in miko

- `src/binaries/maki/` like isekai: `Cargo.toml`, `main.rs`, `config.rs` (incl. `[vpn]`),
  `api/http_server.rs` (public and internal port), version and ready endpoints, `database/`
  with `db_handle.rs` and empty `migrations/{sqlite,mysql}`; workspace `Cargo.toml`
- `GET /v1alpha/project/{id}/resource_count/internal` (no resources yet)
- endpoint `maki` in `ainari_common/src/config.rs`, `EndpontsResp`, `get_endpoints_v1_0.rs`,
  `ainari_clients/src/endpoints.rs`; miko `list_resources_of_project` also asks Maki
- `example_configs/ainari/maki.toml`, `miko.toml`; `testing/local_stack/configs/maki.toml`,
  `miko.toml`; `docs/deployer/config/maki_config.md`, `docs/deployer/database/maki_db.md`, nav in
  `zensical.toml`
- Done when: `cargo test -p maki -p miko -p ainari_clients`, Maki starts with the example config

### Step 10: Maki: deployment

- all places, where isekai is deployed or built (see section 1): `Dockerfile_services` (debian,
  nix), `packages.nix`, `dockerfiles/dockerhub/maki.md`, `docker-compose.yml`, operator
  (`ainari_types.go`, `helpers.go`, deepcopy, CRD, sample, `render/maki.go`, `components.go`,
  `render.go`, `render_test.go`, `templates/maki.toml`, `templates/miko.toml`), `deploy/zarf`,
  `scripts/` (`build_component_image.sh`, `build_docker_images.sh`, `collect-api-specs.sh`,
  `create_zarf_package.sh`, `generate_sbom.sh`), local stack, kind and vagrant setups,
  `.github/workflows/build_test.yml`
- docs: `resource_overview.md`, `repo_structure.md`, `architecture_overview.md` (+ svg),
  local-testing docs, `README.md`
- Done when: `go test ./...` in `deploy/operator`, the local stack starts with Maki

### Step 11: Maki: VPN server API (create, list, get, count, delete)

- migration sqlite + mysql: `vpn_servers`, `vpn_server_peers`; `maki_db.md`
- `database/vpn_server_table.rs`, `database/vpn_server_peer_table.rs` (with permission-tests like
  `meta_virtual_machine_table.rs` of hanami)
- `core/vpn_server.rs`: tunnel-address allocation, server public key (`x25519-dalek` as dependency
  of Maki, version of `Cargo.lock`), rendering of the seed files, client-config template, all with
  unit-tests
- `vpn_server_structs.rs`; endpoints in `api/http_endpoints/vpn_server/` (`create`, `list`, `get`,
  `count`, `delete`); resource count `vpn_server`
- Done when: unit-tests, `cargo test -p maki`; local stack: a VPN server is created, `wg` of a
  client on the host reaches a VM of the network by its internal address

### Step 12: Maki: peers and client-config

- `POST /vpn_server/{uuid}/peer`, `DELETE /vpn_server/{uuid}/peer/{public_key_uuid}`: change the
  rows, render the seed files, `PUT` at hanami; on failure the row change is rolled back
- `GET /vpn_server/{uuid}/client_config/{public_key_uuid}`
- Done when: unit-tests, local stack: a second peer is added and removed without interruption of
  the first one (`ping` runs on), also after a live migration of the VPN-VM

### Step 13: Go SDK and ainarictl

- `src/sdk/go/ainari_sdk/vpn_server.go` (address of Maki from the endpoints, `access_context.go`),
  `public_key.go` (`keyType`), `quota.go`, `image.go` (`SetSystemImage`)
- `src/cli/ainarictl/resources/vpn_server.go` (`create`, `list`, `get`, `delete`, `peer add`,
  `peer remove`, `client-config`), `public_key.go` (`--type wireguard`), `quota.go`, `image.go`
  (`set-system`), registration in `main.go`
- Done when: `go test ./...` in both modules

### Step 14: Python SDK

- `src/sdk/python/ainari_sdk/ainari_sdk/vpn_server.py`, `access_context.py`, `public_key.py`,
  `quota.py`, `image.py`
- Done when: `flake8 src/sdk/python`

### Step 15: dashboard

- new `src/dashboard/app/src/api/maki.ts` (address in `client.ts`, `index.ts`, `auth_context.ts`),
  `omamori.ts`, `ryokan.ts`, `types.ts`
- `components/workload/vpn_server/`: overview, create-modal (network, floating IP, WireGuard keys),
  detail with peers, add/remove peer, client-config with copy-button; entry in `sidebar.vue`
- `components/security/public_key/`: key-type in the upload-modal and as column
- quota-views (`max_vpn_server`), image-view of the admin: system purpose
- Done when: `npm run build` in `src/dashboard/app`

### Step 16: e2e tests, docs, OpenAPI

- `testing/ainari_test/suites/vpn.py` (depends on `floating_ips`): WireGuard key pair with `wg
  genkey`, upload, VPN server, client-config with the private key, `sudo wg-quick up`, ssh to the
  internal address of a VM, add/remove of a second peer, VPN-VM not in the VM-list, cleanup;
  config of the VPN image in `testing/ainari_test/config.py` (`AINARI_VPN_IMAGE_URL`)
- `docs/user/cli_sdk/cli_sdk_docu.md`, `example_workflow.md`, `docs/user/dashboard/dashboard.md`
- `docs/home/features.md`, `architecture_overview.md`, `security_concpets.md` (path of the
  encryption, same-host traffic, revocation by peer removal, private key in the seed-image)
- `docs/developer/sequence_diagrams/vpn_server.md` (creation and peer change), nav in
  `zensical.toml`
- `docs/developer/test_guide.md`: manual test of the VPN
- OpenAPI of Maki (new), hanami, sakura, ryokan, omamori, miko regenerated (or "to regenerate")
- Done when: suite `vpn` passes on the local stack, `make lint-docs`

## 4. Key files

| File | Role |
| ---- | ---- |
| `src/binaries/hanami/src/api/http_endpoints/virtual_machine/reserve_virtual_machine_v1_0.rs` | `reserve()`, network and MLS setup |
| `src/binaries/hanami/src/api/http_endpoints/virtual_machine/delete_virtual_machine_v1_0.rs` | deletion and `cleanup_network` |
| `src/binaries/hanami/src/database/meta_virtual_machine_table.rs` | VM rows, `managed_by` |
| `src/binaries/hanami/src/core/floating_ip.rs` | attach/detach |
| `src/binaries/hanami/src/core/mls.rs` | encryption rules |
| `src/binaries/sakura/src/core/virtual_machine/cloud_hypervisor/create_ch_virtual_machine.rs` | seed-image, boot |
| `src/binaries/sakura/src/api/http_endpoints/virtual_machine/` | user and internal endpoints |
| `src/binaries/isekai/` | template of the crate of Maki |
| `src/binaries/miko/src/core/project_handling.rs` | resource count at project deletion |
| `src/binaries/omamori/src/api/http_endpoints/public_key/` | key upload |
| `src/binaries/ryokan/src/database/image_table.rs` | images |
| `src/libs/rust/ainari_api_structs/src/` | request/response structs |
| `src/libs/rust/ainari_clients/src/` | internal clients |
| `docs/developer/sequence_diagrams/network_crypto_key_exchange.md` | IPsec/MLS background |

## 5. Open points for later

- LBaaS and DNSaaS as further modules of Maki (several networks of a managed VM, if needed).
- arm64 version of the VPN image: needs an architecture of the hanami hosts and ryokan images,
  system images per purpose and architecture, and a placement on a matching host (the same gap
  exists for the images of normal VMs).
- Background reconciliation between Maki and hanami (needs API-key-only internal endpoints of
  hanami or a service identity of Maki).
- Backup and restore of VPN servers by isekai (definition, peers and server secret; the disk has no
  user data and can be rebuilt from the system image).
- Start, stop and reboot of VPN servers over Maki.
- Revocation of a peer, when its WireGuard key is deleted in omamori.
- Several VPN servers for high availability, configurable port, IPv6, DNS for the clients.
- Placement of the VPN-VM on a host without other VMs of the network, if same-host traffic should
  be avoided.

## 6. Commands

```bash
cargo fmt
cargo clippy --all-targets --all-features
cargo test -p <crate> -- --test-threads=1       # maki, hanami, sakura, omamori, ryokan, miko, ...
(cd deploy/operator && go test ./...)
(cd src/sdk/go/ainari_sdk && go test ./...)
(cd src/cli/ainarictl && go test ./...)
flake8 src/sdk/python
(cd src/dashboard/app && npm run build)
shellcheck scripts/build_vpn_image.sh scripts/vpn_image/ainari-vpn-apply
make lint-docs
```
