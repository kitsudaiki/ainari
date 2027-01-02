# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### BREAKING-CHANGES

- MFA with OTP (#1283):
    - `POST /v1alpha/token` of miko returns the untagged `CreateTokenResp`: the tokens like before,
      or an `MfaChallengeResp` with `mfa_token`, if the user needs a second factor. Clients
      distinguish both by `mfa_token`.
- Object store (#1285):
    - the quota of a project has the new limits `max_object` and `max_object_size`, which are
      required by `PUT /v1alpha/quota/{project_id}/admin` of miko and are part of the quota in a
      backup, so older backups can't be restored anymore. `SetQuota` of the Go-SDK has two new
      parameters.
    - `POST /v1alpha/backup/{backup_uuid}/copy/internal` of ryokan requires `resource` (`IMAGE` or
      `OBJECT`), `image_uuid` was renamed to `resource_uuid`
    - `CreateProjectBackup` of the Go-SDK has the new parameter `includeObjects`

### Added

- MFA with OTP (#1283):
    - tables `mfa_methods`, `mfa_recovery_codes` and `mfa_challenges` in miko for the
      multi-factor authentication with TOTP (RFC 6238) and one-time recovery-codes
    - options `mfa_required` (`none`, `admins` or `all`), `mfa_issuer`, `mfa_challenge_lifetime`,
      `mfa_max_failed_attempts` and `mfa_lockout_time` in `[auth]` of miko
    - self-service endpoints of miko under `/v1alpha/mfa`: status, enrollment with secret,
      `otpauth://`-URI and QR-code, confirmation with the first code, disable and new
      recovery-codes
    - `DELETE /v1alpha/user/{user_id}/mfa/admin` of miko to reset the MFA of a user
    - `mfa_enabled` in the user-responses of miko
    - two-step login: the grants `mfa_otp` and `mfa_recovery_code` of `POST /v1alpha/token`
      complete a login with the `mfa_token`. Wrong codes are limited per login and lock the
      method, a code and a recovery-code can only be used once.
    - enforced enrollment at the login with `POST /v1alpha/token/mfa/{kind}` and
      `POST /v1alpha/token/mfa/{kind}/confirm`, which are authenticated by the `mfa_token`
- Object store (#1285):
    - quota of the object store of a project in miko: `max_object` (number of files and
      directories, default `10000`) and `max_object_size` (size of all files in GiB, default
      `10`), also in the CLI, the SDKs and the quota-dialog of the dashboard
    - `allow_without_token` of the auth-middleware of `ainari_api`: a service can allow single
      requests without the token of a user, internal endpoints still need the internal API-key
    - internal endpoints of onsen for the files of the object store, which are stored under
      `objects/<xx>/<file_uuid>`: upload, download without token of a user and batch-delete
      (`/v1alpha/object/...`), with the matching client functions in `ainari_clients`
    - object store in ryokan with the tables `object_stores`, `objects` and `object_uploads`:
      get a file or directory, create directories, upload and download files and get the usage
      (`/v1alpha/object/...`). The files are encrypted with one secret per project in omamori.
    - config-section `[object_store]` of ryokan with `max_file_size` and `public_file_key`
    - move, rename and delete (also recursive) of files and directories of the object store. The
      secret of the project is deleted with its last private file.
    - public access of files and directories of the object store (`PUT /v1alpha/object/public`):
      public entries are reachable without token over `GET /v1alpha/public/{project_id}/{path}`
      (json- or html-listing for directories) and their `public_url`. Public files are
      re-encrypted with `object_store.public_file_key` of the config, also on moves into or out
      of a public directory.
    - the object store is part of project-backups (`include_objects`, default `true`) and is
      restored by its paths: existing entries are kept (skipped) or replaced with `force`, other
      entries are deleted with `prune`. The restore-plan shows the numbers and the quota of it.
    - dashboard: new view "Files" in the storage-section with upload of files and directories
      (also by drag and drop), download, move, delete and public access, gauges of the quota of
      the object store and the option to leave it out of a backup
    - `ainarictl object list|mkdir|upload|download|move|delete|public|usage` and the matching
      functions of the Go- and Python-SDK, `--without_objects` of `ainarictl backup create_project`
      and `include_objects` of the SDKs
    - e2e-suite `objects` with upload, download, move, delete, quota, public access without token
      and backup and restore of the object store
    - the uploads of the Go- and Python-SDK send the content-type of the file by its extension
      instead of `application/octet-stream`

## v0.25.0

### BREAKING-CHANGES

- shared volumes in onsen (#1194):
    - the quota of a project has the new limits `max_volume` and `max_volume_size`, which are
      required by `PUT /v1alpha/quota/{project_id}/admin` of miko and are part of the quota in a
      backup, so backups of older versions can't be restored anymore. `SetQuota` of the Go-SDK
      has two new parameters.
    - the size of the local root-disk is part of the vm-type now (`disk_size`, required at its
      creation) and was removed from `POST /v1alpha/virtual_machine` of hanami, which rejects it
      with `400`. Existing vm-types got 5 GiB. `ainarictl vm create` has no `-d` anymore,
      `ReserveVirtualMachine` (Go) and `reserve_virtual_machine` (Python) have no disk-size, and
      `CreateVmType` / `create_vm_type` need it.
    - neko listens on the unix-socket `NEKO_SOCKET_PATH` instead of `127.0.0.1:54515`, and
      `ReserveVirtualMachine` / `CreateVirtualMachine` of the Go-SDK have a new parameter for the
      disk-type and the volume
    - `MigrateVirtualMachine` of the Go-SDK has the new parameter `live`
- sakura migration import sends the internal API-key to an address of the request (#1257):
    - `source_address` was removed from the internal migration-requests `migration/internal` and
      `migration/live/receive/internal` of sakura, the target host reads the source host from
      hanami instead
- storage network for the volumes (#1251):
    - the volumes require a storage network: `onsen.backend.local.nfsServer` and the fallback to the
      address of the node were removed from the CRD, which rejects `nfsExport` without
      `sakura.storageNetwork.iface` and `onsen.backend.local.storageAddresses`
    - the zarf-variable `ONSEN_NFS_SERVER` was replaced by `ONSEN_STORAGE_ADDRESSES` and
      `SAKURA_STORAGE_IFACE`
    - the container `nfs` of docker-compose is only attached to the new network `ainari-storage`
      and not to `ainari-net` anymore, `nfs_server` of the local onsen is `172.32.0.12`

### Added

- shared volumes in onsen (#1194):
    - volumes of the local storage-backend of onsen: sparse files in `<location>/volumes`, which
      the deployer exports over NFS to the sakura-hosts (`nfs_server` and `nfs_export` in
      `[storage.local]`), with internal endpoints to create, resize, delete, copy and get the
      connection of a volume
    - internal endpoint `GET /v1alpha/backend/internal` of onsen with the backend-type, the
      volume-support and the capacity of the storage
    - onsen registers its `backend_type` and `supports_volumes` at ryokan, which stores them in the
      new columns of the table `hosts` and shows them in the host-admin-API, `ainarictl onsen_host`
      and the host-overview of the dashboard
    - volumes as new resource of ryokan with the table `volumes` and the endpoints to create,
      list, get, count, resize (only grow) and delete volumes under `/v1alpha/volume`. Every
      volume gets its own secret in omamori and is stored on a random onsen-host, which supports
      volumes and is no backup-target.
    - quota of the volumes of a project in miko: `max_volume` (default `10`) and
      `max_volume_size` (size of all volumes in GiB, default `100`), also in the CLI, the SDKs and
      the quota-dialog of the dashboard
    - `ainarictl volume create|list|get|resize|delete` and the matching functions of the Go- and
      Python-SDK
    - `disk_size` of the vm-types (`ainarictl vm_type create|update -d`) and `disk_type` (`LOCAL`
      or `VOLUME`) of the virtual machines in hanami and sakura. A virtual machine with
      `disk_type` `VOLUME` only allocates cores and memory on its host, so it is also placed on a
      host with a full disk.
    - virtual machines with a volume as root-disk: sakura attaches the volume in ryokan, mounts the
      NFS-export of its onsen-host, maps its file to a loop-device and opens it with LUKS. A new
      volume is formatted and gets the image, a used volume boots the virtual machine with its
      content. Deleting the virtual machine detaches its volume, which stays.
    - internal endpoints of ryokan to get, attach, confirm and detach a volume
    - neko executes the privileged steps of the volumes for sakura with the new rules for mount,
      losetup, cryptsetup and chown of its allow-list. The key of LUKS is only given over stdin.
    - `ainarictl vm create --volume_size <GiB>` / `--volume <uuid>`, `CreateFullVirtualMachine`
      (Go) and `create_full_virtual_machine` (Python), which remove an own volume again, if the
      virtual machine can't be created
    - section `[volumes]` in the config of sakura, the containers `neko`, `neko-2` and `nfs` in the
      docker-compose setup and the e2e-tests of the virtual machines with a volume
    - snapshots of virtual machines with a volume as root-disk: the snapshot is a new volume with
      `is_snapshot`, into which sakura copies the content of the volume. It counts to the
      volume-quota and can't be the root-disk of a virtual machine.
    - restore of a snapshot-volume with `volume_uuid` in `snapshot_restore` of sakura,
      `ainarictl task create snapshot_restore -v`, `CreateSnapshotVolumeRestoreTask` (Go) and
      `create_snapshot_volume_restore_task` (Python). Ryokan copies the snapshot within the onsen
      and switches the volume to the copy, after the virtual machine was booted with it.
    - internal endpoints of ryokan to register a snapshot-volume, to set its status and to start
      and finish a restore
    - cold migration of virtual machines with a volume: the volume is not transferred, but opened
      by the target host, it stays attached to the virtual machine during the migration
    - live migration of running virtual machines with a volume with cloud-hypervisor: its memory
      is sent over a websocket of the internal api between the sakura-hosts, which is only
      accepted with a one-time token of the migration. `live` of
      `POST /v1alpha/virtual_machine/{uuid}/migrate/admin` (default for a running virtual machine
      with a volume), `ainarictl vm migrate --live` and `live` of the Go- and Python-SDK.
    - internal endpoints of ryokan to start and finish the migration of a volume and
      `POST /v1alpha/volume/{uuid}/force_detach/admin` to release a volume of a dead sakura-host
    - dashboard: tab of the volumes (create, resize, info, delete), selection of the root-disk in
      the dialog of a new virtual machine (local disk, new or existing volume), snapshot-volumes
      in the dialogs of the snapshots, option of the live migration and the usage of the
      volume-quota in the overview
    - backups of isekai contain virtual machines with a volume, which are restored with a new
      volume of the same size
    - operator: `onsen.backend` (`type` `local` with `nfsServer`, `nfsExport` and
      `volumesHostPath`), `sakura.nekoImage` and `sakura.volumesHostPath` in the `Ainari`-CRD.
      Every sakura-pod gets the privileged sidecar `neko`.
    - nix-based image `kitsudaiki/neko` in the CI, in the zarf-package (with the variables
      `ONSEN_NFS_SERVER` and `ONSEN_NFS_EXPORT`) and in the vagrant-setup, whose onsen-machines
      export the volumes over NFS
    - sequence-diagrams of the attachment of a volume and of the live migration
    - http-tests of the volume-endpoints of ryokan with fakes of miko, omamori and onsen
- optional light theme for the dashboard (#1266):
    - light theme, which can be switched by a toggle-switch in the menu of the user in the topbar
      and is stored in the browser
- storage network for the volumes (#1251):
    - `sakura.storageNetwork.iface` in the CRD and `volumes.storage_iface` of sakura: interface of
      the storage network, which is moved into the pods of sakura from the outside and which sakura
      waits for at its start
    - `onsen.backend.local.storageAddresses` in the CRD: storage-address of every onsen-node by
      its name. Every onsen-pod reports the address of its node as `nfs_server` and fails at its
      start, if its node has none.
    - sakura releases the stale LUKS-mappings, loop-devices and NFS-mounts of a previous pod at its
      start, if it runs in another network-namespace than the one of the mounts, so a NFS-mount
      doesn't keep the network-namespace of a gone pod alive. A restart of only the container keeps
      the volumes open.
    - neko allows `losetup --list --noheadings --raw --output NAME,BACK-MAJ:MIN` and
      `umount --force --lazy` on the mount-points of the volumes for this cleanup
    - docker-compose: network `ainari-storage` (`172.32.0.0/24`) with the interface `storage0` in
      the network-namespaces of the sakura-hosts
    - vagrant: libvirt-network `ainari-vagrant-storage` (`192.168.58.0/24`), the NFS-servers of
      the onsen-machines only listen on it and only export to it
    - operator-test of the CEL-rule of the CRD and unit-tests of the cleanup of sakura
    - docs of the storage network in the kubernetes-installation, the network-overview, the
      security-concepts, the local setups and the architecture-graphics, and a check of the
      NFS-traffic with `tcpdump` in the test-guide

### Changed

- shared volumes in onsen (#1194):
    - the storage of onsen is selected by `[storage] backend` (only `local` at the moment) and
      configured in `[storage.local]`. The old `storage.location` is deprecated, but still read.
    - the directory `volumes` within the storage-location of onsen is reserved for the volumes and
      can't be accessed over the file-API anymore
    - a project with volumes can't be deleted, an onsen-host with volumes can neither be deleted
      nor be marked as backup-target
    - `image_uuid` of `snapshot_restore` of sakura is optional, a snapshot-image can only be
      restored into a virtual machine with a local disk
    - omamori clones the secret of a resource for a resource of the same kind, like the secret of
      a snapshot-volume for its copy during a restore
    - the internal reservation of hanami accepts the `disk_size` 0 for a virtual machine with a
      volume
- storage network for the volumes (#1251):
    - vagrant: `files/ainari-underlay.sh` was replaced by the generic `files/ainari-pod-iface.sh`,
      which runs as template-service `ainari-pod-iface@underlay` and `ainari-pod-iface@storage`
- the debian-based image of sakura contains `procps`, so a cloud-hypervisor process, which doesn't
  react on its api anymore, can be killed
- the CI tests the docker-build of the dashboard also before merging, not only on `develop`
- new architecture overview in the docs (SVG), which groups the components by hosts

### Fixed

- internal endpoints reachable over the external port with percent-encoded paths (#1256):
    - the auth-middlewares check the decoded path, which is used by the router, so a path like
      `/v1alpha/host/interna%6C` is handled as internal endpoint and needs the internal port and
      the internal API-key
- sakura migration import sends the internal API-key to an address of the request (#1257):
    - the target host reads the source host of a migration from hanami, so its internal API-key
      is only sent to a registered sakura-host
    - the description of the source host is rejected, if it belongs to another virtual machine
      or to a foreign project of a user, who is not an admin
- Neko allows NFS-mounts with setuid-binaries and device-files (#1258):
    - the NFS-exports of the volumes are mounted with `nosuid,nodev,noexec`, and neko rejects
      every NFS-mount without these options

### Removed

- Neko allows ip-changes on all interfaces of the host (#1259):
    - the unused rules of neko for `ip tuntap`, `ip link`, `ip addr` and `ethtool` were removed,
      so a compromised sakura can't change the network of the host over neko anymore

## v0.24.0

### BREAKING-CHANGES

- REST-API of onsen instead of grpc and wireguard (#1185):
    - removed the field `global.wireguard` from the `Ainari`-CRD, so it has to be removed from
      existing resources
    - onsen requires the new config-group `[api]` and registers the address of its internal api
      (default port `10426`, in kubernetes
      `https://<pod>.<service>.<namespace>.svc.cluster.local:8443`) instead of the grpc-address
      with port `50051`. Ryokan knows the onsen-hosts and the location of the images and snapshots
      by these addresses, so an existing deployment registers its onsen-hosts as new hosts, their
      backup-target marks have to be set again and the existing images and snapshots can't be
      read anymore without updating their `onsen_address` in the database of ryokan.
- improved MLS key-exchange of the network-encryption (#1195):
    - new messages between torii and izakaya for the key-exchange, so all torii and izakaya have
      to be updated together. The torii drop their persisted MLS-state in the old format and join
      their groups again with new keys.
- new token-handling with asymmetric signing and local verification (#1086), all components,
  SDKs, the cli and the dashboard have to be updated together and all users have to log in again:
    - miko signs the tokens asymmetrically (ES384 by default) instead of HS256 with a shared
      secret, so old tokens are invalid
    - config of miko: `auth.token_key_path` is replaced by `auth.signing_key_path` (PKCS#8 PEM)
      and `auth.token_expire_time` by `auth.access_token_expire_time` (default `300`)
    - secret `token-key` of the operator is replaced by `token-signing-key`, the field
      `miko.token.expireTime` of the `Ainari`-CRD by `accessTokenExpireTime`,
      `maxSessionLifetime` and `maxJobSessionLifetime`
    - the `[miko] address` of all components has to reach the internal port of miko
    - removed `PUT /v1alpha/token` and `PUT /v1alpha/token/project/admin`, replaced by the
      refresh-grant of `POST /v1alpha/token`
    - access-tokens expire after 5 minutes instead of 1 hour, so clients have to refresh them with
      the refresh-token of their session. A session ends after 6 hours, then a new login is
      required.
- update of cloud-hypervisor in sakura to v55.0 (#1228):
    - the sakura-hosts require a kernel of at least 6.8

### Added

- improved SBOM (#1072):
    - Added SBOM-creation for npm packages of the dashboard and go packages of the
      kubernetes operator too
    - SBOM is now created in the CI and pushed to the file-share
- REST-API of onsen (#1185):
    - internal endpoints for the files and directories, which replace the grpc-connection from
      ryokan and sakura to onsen. Like the APIs of all other components, it verifies the token of
      the user and is secured by TLS in kubernetes.
- improved MLS key-exchange of the network-encryption (#1195):
    - new internal endpoint `GET /v1alpha/network_crypto/mls/status/internal` of torii, which
      shows the state of the key-exchange with every other torii of each network
    - new config-value `mls.commit_delay` of izakaya (default `1000` milliseconds), within which
      queued additions and removals of a group are made with one commit
- new token-handling with asymmetric signing and local verification (#1086):
    - sessions with refresh-tokens (rotation and reuse-detection) and a maximal lifetime, logout
      (`DELETE /v1alpha/token`), logout everywhere (`DELETE /v1alpha/token/all`) and the
      revocation of the sessions of a user by an admin
      (`DELETE /v1alpha/user/{user_id}/tokens/admin`)
    - job-sessions for long-running jobs of isekai, hanami and sakura, which are not ended by a
      logout of the user
    - public keys of miko at `GET /v1alpha/token/keys` and the revocation-state for the other
      components at `GET /v1alpha/token/state/internal`
    - optional `project_id` of `POST /v1alpha/backup` of isekai, so admins can back up other
      projects
    - `ainarictl token revoke-all` and `switch_project`, `logout` and `logout_everywhere` in the
      SDKs
    - new config-values of miko in `[auth]`: `signing_algorithm` (`ES384`, `EdDSA` or `RS512` with
      at least 4096 bits), `verification_keys` (additional public keys, e.g. for a key-change),
      `max_session_lifetime` and `max_job_session_lifetime` (default 6 hours) and
      `revocation_sync_interval` (default 5 seconds)
    - new tables `sessions` and `auth_tombstones` and the column `users.token_version` in the
      database of miko, which are created by the migrations at the start
    - `effective_after` in the responses of the lock-endpoints of miko, after which all components
      know the change of the lock
    - `503`, if a component can't verify tokens, because it has no keys of miko yet, or if its
      revocation-state is outdated for a write
    - e2e-tests for the refresh, the project-switch, the logout and the logout everywhere, and
      `testing/local_stack/miko_down_test.py` for the components without miko
- fuzzing (#1232):
    - cargo-fuzz targets in `fuzz/` for the ssh-public-keys, the in-memory encryption, the
      ranges of the packet filters, the MLS membership-grants, the paths of the file-operations
      and the token-payload of the requests
    - cargo-fuzz targets for the SNI of the proxies and the mac-addresses of torii and the
      backup-manifest of isekai
    - ClusterFuzzLite, which fuzzes all targets on each pull-request
    - Go fuzz tests for the TOML-configs and the keys of the operator and the log-filters of the
      Go-SDK

### Changed

- new token-handling with asymmetric signing and local verification (#1086):
    - the components verify the tokens locally with the public keys and the synced
      revocation-state of miko, instead of asking miko for every request. Revoked tokens are
      rejected by all components within the `revocation_sync_interval` of miko (default 5
      seconds). Without miko, the tokens are accepted until they expire and writes of users are
      rejected, as soon as the state is outdated.
    - isekai waits after the lock of a project, until all components know the lock
    - the SDKs and the dashboard refresh the access-tokens automatically, before they expire and
      after a `401`. The dashboard switches the project with the refresh and ends its session at
      the logout, `ainarictl` ends the session of every command after the command.
    - the token of a user is invalidated by every change of its projects and roles, also in its
      other projects, and is refreshed automatically by the clients
- improved MLS key-exchange of the network-encryption (#1195):
    - the keys of the network-encryption are switched per pair of torii, coordinated by signed and
      encrypted MLS-messages between the two torii instead of the rounds of izakaya. A slow or
      silent torii only holds back its own connections, and izakaya can't drop traffic by
      switching or removing keys too early.
    - a torii, which joins a network, only gets new keys for its own connections, so it can't
      derive the keys of the traffic between the other torii and the existing connections are not
      changed
    - old incoming keys are removed, when no packet arrives with them anymore, instead of after a
      fixed time
- update of cloud-hypervisor in sakura to v55.0 (#1228):
    - updated from v53.0 to v55.0, the nix-based image takes it from nixpkgs again
    - sakura sets the image-type `Raw` of the disks of the VMs, because cloud-hypervisor doesn't
      detect it anymore

### Fixed

- internal error-messages of tasks and jobs were written into the task messages, 
  which was wrong, because internal error-messages are only allowed to be 
  pushed into the error-log, but the user is never alloed to see them
- fixed backup conflict while create project-backup for multiple VMs of the same 
  project within the same host
- removed `unwrap()`, `expect()` and `panic!` from the non-test code, so errors are returned or
  logged instead of aborting the whole process. Poisoned locks are recovered. (#1114)
- sakura crashed on hosts with less than three cpu-threads, because no worker-thread was created
- updated Go to 1.26.12 / 1.27.5, `golang.org/x/net` to 0.64.0 and `vite` to 6.4.6 to fix the
  vulnerabilities GO-2026-7051, GO-2026-7052 and GHSA-p4f5-76q4-ffq7

### Removed

- REST-API of onsen (#1185):
    - removed the wireguard-tunnel between ryokan, onsen and sakura from the kubernetes-operator,
      together with the wireguard-tools, iptables, iproute2 and sudo in the images of ryokan,
      onsen and sakura
    - removed the grpc-server of onsen and its protobuf-definition `onsen_upload.proto`
- improved MLS key-exchange of the network-encryption (#1195):
    - removed the key-rotation rounds of izakaya with the endpoint
      `POST /v1alpha/mls_group/{vni}/round/internal`
- update of cloud-hypervisor in sakura to v55.0 (#1228):
    - removed the rustls-patch of cloud-hypervisor v53.0 from the nix-based image

## v0.23.0

### BREAKING-CHANGES

- replaced torii ports by a new address approach

### Added

- backup and restore of virtual machines and whole projects with the new component "Isekai":
    - backups are encrypted with a passphrase of the user and stored as self-contained package on
      onsen-hosts, which an admin marked as backup-target, and never on normal onsen-hosts
    - restore into the own or another project, with `force` to overwrite existing resources and
      `prune` to delete the resources, which are not part of the backup, and a dry-run to check the
      plan of the restore before
    - import of backups, which were copied from another deployment, for a disaster-recovery
    - new backup-commands in CLI, python- and go-SDK and a backups-view in the dashboard
    - deployed by docker-compose, the operator (with an own onsen for the backups) and zarf
- lock of projects: while a backup or restore runs, the resources of the project can only be read.
  Admins can lock and unlock projects manually, for example after a failed restore.
- added to CI:
    - spell-checker
    - markdown-linter
    - license check
    - go-linter
    - docker-scout check
- when sakura restarts, now the list of existing VMs instead of deleted VMs is send to hanami 
  to sync the database of hanami
- added to docs:
    - first version of AI_POLICY.md
    - resouces overview for the kuberentes-operator
    - first security-concept
- new script to automatically check, if the tenant traffic between sakura-hosts in the 
  test-envrionment is encrpted

### Changed

- write-requests to a locked project are rejected with `423 Locked` by all components
- updated dashboard-styling
- synced go-versions used in the repo to version 1.26.10
- mac-addresses and internal-ip addresses are now choosen random and not by counting up
- database rows are now not marked as deleted anymore, but instead hard deleted from the db
- update virtual-machine- and host-rows in dashboard, so the content is not so pressed anymore
- update the icon of the image in the sidebar of the dashboard
- changed image-icon in dashboard
- moved internally used common functions like the error-mapper into separate files
  for cleaner code in the ainari-libraries
- tenant traffic now runs over a separate network and not in the same network like the 
  management-traffic

### Fixed

- fixed all findings of the new CI-checks
- removed old dead-code marked, which were not valid anymore
- add migration-lock in DB to fix migration in setups with replicated controller nodes

### Removed

- removed flag from operator to disable izakaya
- removed `deleted_at`, `deleted_by` and `status` columns from database-tables

## v0.22.0

### BREAKING-CHANGES

- the helm-chart of `deploy/k8s/ainari` was removed. The whole stack is deployed on kubernetes by
  the new operator instead.
- the ingresses of ingress-nginx were replaced by TLSRoutes of the gateway-api, which still pass the
  tls-connections through to the nginx-sidecars of the components. `deploy/k8s/gateway.yaml`
  replaces `deploy/k8s/ingress-nginx-controller.yaml`.
- the proxies of torii share a single port instead of having one port each. Torii picks the proxy
  of a connection by the server name (SNI) of its TLS-connection, which it doesn't terminate:
    - every virtual machine is reachable at `https://<vm-uuid>.<domain>:<port>`, which stays the
      same, when it is migrated, and doesn't reveal the sakura-host. The proxy of a virtual
      machine has the same uuid as the virtual machine.
    - `torii_port` and `proxy_port` of the virtual machines are replaced by `torii_address` and
      `proxy_address`, `port` of the proxies by `address`. The functions of the python- and
      go-sdk take the address instead of the port.
    - the section `[ports]` of the config of torii is replaced by `[proxy]` with its `domain`,
      `torii.portRange` of the operator by `torii.proxy`
    - the external api of the sakura-hosts has to be served over https with a certificate for
      `*.<domain>`. The operator creates it, the docker-compose setup gets an nginx-sidecar for it.

### Added

- enable the encrypted tenant networks:
    - added new key-exchange based on MLS with OpenMKS library
    - added new component "Izakaya" as MLS-server to orchestrate the key-exchange
    - optional flag for network-create to use no network-encryption (per default enabled)
- new optional secret_uuid field was added for image upload to used custom already uploaded 
- new optional secret_uuid field was added for snapshot create to used custom already uploaded 
- secret owner to avoid conflics. User can not delete autogenerated secrets and internal services
  can not delete the key the user provided them.
- isolated sakura-hosts, which are only used by the virtual machines of a single project:
    - new admin-endpoint to set the isolation of a host, while no virtual machine runs on it
    - optional flag for virtual-machine-create to use only isolated hosts (per default disabled)
    - an isolated host is bound to the project of its first virtual machine and released again,
      when its last virtual machine is deleted
- kubernetes-operator in `deploy/operator`, which deploys the whole stack from a single
  custom-resource of the kind `Ainari`:
    - generates all keys and passwords once into secrets, which are never changed afterwards
    - creates the wireguard-configs itself and connects every onsen with every ryokan and every
      sakura, so onsen and ryokan can run with multiple replicas
    - the kind- and the vagrant-setup deploy the stack with the operator
- offline-installation of the whole stack with zarf in `deploy/zarf`:
    - `scripts/create_zarf_package.sh` creates a package with the operator, the images of all
      components, cert-manager and Envoy Gateway, together with the binary and init-package of zarf
    - the package deploys the stack on a kubernetes without access to the internet
- cold migration of virtual machines to another sakura-host:
    - new admin-endpoint in hanami to move a virtual machine to a given host, which runs in the
      background and rolls back to the old host, if it fails
    - the disk is transferred directly between the sakura-hosts as compressed and checksummed
      stream, without a temporary copy and with the unused parts of the disk kept sparse
    - the virtual machine keeps its uuid, address, proxy-address and packet-filters and is started
      again on the new host, if it was running before
    - the token of the admin is renewed during the migration, so it can take longer than the
      lifetime of a token
    - new cli-command `ainarictl vm migrate` and functions in the python- and go-sdk
- proxies of the torii can be pointed to another target, while they keep their address
- optional field `host_uuid` for virtual-machine-create, with which an admin places the virtual
  machine on a specific sakura-host. It fails, if the host has not enough free resources. It is
  available as `--host` in `ainarictl vm create` and in the python- and go-sdk.
- new component omikuji for central error- and audit-logging
- updates for images:
    - images storing now also the file type and size
    - image-status: "ENCRYPTING", "UPLOADING" and "READY"
    - images and snapshots can only be used, when they are READY
    - image upload progress bar for CLI and dashboard
- new option `global.debug` of the operator to enable the debug-logs of all components (per
  default disabled)

### Changed

- passphrases are hashed with argon2id instead of a salted sha256-hash. Existing hashes are
  upgraded automatically at the next login of the user.
- the operator renders all configs with `debug = false` and `RUST_LOG=info`, as long as
  `global.debug` is not enabled

### Fixed

- updates for the compute hosts to survive a reboot
- comparison of secrets like the internal API-key in constant time and wipe them from memory,
  when they are not used anymore
- omamori takes the keys and nonces directly from the random-generator of the operating system and
  fails, if it is not available
- the go-sdk doesn't change the `http.DefaultTransport` of the process anymore, so the option to
  skip the tls-verification doesn't affect other http-clients of the same process

## v0.21.0

### BREAKING-CHANGES

- upgrade path for database-tables (just work after this release, so now it is still a DB breaking change)
- Hanami now has the get port and list port endpoints and forward them to Torii, so Torii now has no external endpoints anymore
- is_project_admin was now changed into project_role
- quota's are now bound to projects instead of users
- the number of cores and the memory of a new virtual machine are now defined by a vm-type, whose
  UUID replaces `number_of_cores` and `memory_size` in the request to reserve a virtual machine

### Added

- optional MySQL-database for miko, hanami, omamori and ryokan as alternative to the local
  SQLite-database. The new config-value `database_type` selects between the config-groups
  `[sqlite]`, which replaces the old `[database]`-group, and `[mysql]`. The password of the
  MySQL-database is read from the env-variable `AINARI_MYSQL_PASSWORD`.
- Redundant control plane in Kubernetes setup for HA setups
- in kubernetes setup, now it is checked if the internal requests really coming from internal components
- new script collection to automatically all endpoints and ssh access automatically
- Torii now stores all data in its database and can restore the old eBPF-state after a reboot
- new endpoints in Miko: 
    - add_user_to_project
    - remove_user_from_project
    - set_project_role 
    - list_user_projects
    - list_users_in_project
    - list_users_in_project_admin
- in the login, a user can now define the project to login
- new project-roles: admin, member and observer
- new option in the dashboard to switch to another project after login
- new member overview for projects was added for the admin, where the admin can add
  and remove users to and from project and switch their roles within a project
- vm-types in hanami, which define the number of cores and the memory of virtual machines. Every
  user can list them, only admins can create, update and delete them. They are available in the
  sdks, the cli and in a new admin-page of the dashboard.
- added endpoints to change the passphrase of a user
- made network filter rules now available for the user

### Changed

- deleting a project is only allowed, if the project contains no resources anymore and no user
  with the role admin or member is assigned to it. Together with
  the project, its quota and the assignments of its users are deleted.
- deleting a user is only allowed, if its default-project contains no resources anymore. Before
  the delete, all admins and members of the default-project are made observers, to prevent the
  creation of new resources during the delete. The user is deleted together with its
  default-project and removed from all other projects, which are never deleted.
- tokens are checked against the current state of miko with every request, so they are
  invalidated immediately, when their user is deleted, removed from the project of the token or
  gets another role within the project.
- the default-project of a user can only be deleted together with the user, which always deletes
  it. A user can also not be removed from its own default-project or made an observer there.
- VMs are now gracefully shutdown
- Dockercontainers are now using Nix. The Dockerfiles exist in two variants:
  `dockerfiles/nix_based` for the CI and the vagrant-setup and `dockerfiles/debian_based` for the
  easier debugging in the docker-compose- and kind-setup. The base-image is split into
  `kitsudaiki/ainari_build_base_nix` and `kitsudaiki/ainari_build_base_debian`.
- Token renew-endpoint now optionally takes a project-id to switch to another project

### Fixed

- VMs powered off from within the VM were not be able to start by the IaaS again
- fixed broken error-handling in tasks in Sakura, which resulted that internal 404 and 409 error were returned as 500
- the old cleanup of the Torii- and Sakura-DB in case of a restart was removed

## v0.20.0

### BREAKING-CHANGES

#### EVERYTHING

Complete rework of the project into an IaaS software:
- outsourced the old artificial neural network core into the side-project: https://github.com/kitsudaiki/saki
- integrated the Cloud-Hypervisor to create virtual machines istead of neural networks
    - create VM
    - delete VM
    - start VM
    - stop VM
    - reboot VM
    - save root disk of VM as encrypted snapshot
    - restore old VM state based on existing encrypted snapshot
- manage images and snapshots instead of datasets
    - upload images encrypted
    - use them to create the root-disk for the virtual machines
- define tenant networks
- manage floating-ips
- upload pulib-key for virtual machines
- added new network layer to torii
    - in Rust with eBPF
    - create routes between VMs on different physical hosts
    - IPsec encryption for routes
    - packet filter for routes
    - floating-ips to access VMs
- improved database tables

### Added

- new ways to automatically deploy locally started with a new makefile
    - docker-compose setup
    - kind (kubernetes in docker) setup
    - new vagrant setup

### Changed

- updated documentation
- updated dashboard with better styling
- replaced logo, because the old one was moved to the saki-repo
- logging also to files possible now
- database-tables are created and updated by versioned diesel-migrations, which are embedded into
  the binaries, instead of hard-coded SQL-statements

---
---

## v0.11.1

(Changes since v0.11.0)

### Changed

- various dependency updates, also to fix vulnerabilities in these dependencies

## v0.11.0

(Changes since v0.10.0)

### BREAKING-CHANGES

#### API-Breaking

- renamed cluster to model

#### Database-Breaking

- in the meta-cluster table of hanami the name of the cluster is now also stored
- renamed cluster to model

#### Checkpoint-Breaking

- block-size was changed from 128 to 512 as workaround for a conceptional bug in bigger tests

### Added

- Vagrantfile with ansible playbook to deploy multiple virtual machines with a kubernestes with fully deployed ainari-setup and sdk-api-test
- image pull-policy can now be changed by the helm-values
- support other namespaces thand "default"
- support for multiple sakura instances
- validation for task-input to avoid a mismatch between given input and the model
- validation for task-input to avoid a mismatch between given input and the dataset
- dashboard:
    - added error-popups
    - validation of input-fields and error-message for invalid inputs
    - added cluster-list without actions to overview-page
    - automatic logout in case the token is expired
    - quota-management was added to the admin-section of the dashboard
    - dataset list in the dashboard now prints the number of rows and columns
    - cluster list in the dashboard now prints the cluster adress
- added forecast-length as new parameter for train-tasks (only via python-sdk at the moment)

### Changed

- changed the image-build process for the new vagrant-test-setup
- sakura and onsen are now statefulsets within the kubernetes setup
- changed learning-factor from 0.1 to 0.05 for core-blocks
- changed border-value from 0.05 to 0.1
- dashboard
    - updated imports
    - messages when api-requests failed
    - new progress-bar for task-progress with live update of the current task progress
    - hide admin-section in case that the user is not an admin
    - user-logo in the right upper corner now is always white with the starting letter of the user-id
    - gauge-charts of the overview-page now has animation
    - disabled the hexagon background pattern in the left upper corner again

### Fixed

- fixed broken version-output of the pre-build docker images
- restart of hanami and sakura instance in regard of the cluster was now fixed to avoid broken cluster and hosts after restart
- restarts of the same sakura-host doesn't result in duplications in hanami anymore
- progress-bar in dashboard for multiple epochs is now calculated correctly
- fixed number of output-values in case of int and float output-type
- task-abort-endpoint not works
- task-abort-modal was fixed in the dashboard
- fixed delete model with running tasks
- race-condition in resizing of the model was fixed (hopefully)

## v0.10.0

(Changes since v0.9.0)

### BREAKING-CHANGES

#### API-Breaking

- split "hanami" into a new "hanami", "sakura" and "torii"
- added new component named "Miko", where the endpoints for tokens, users and projects moved to.
- Sakura now uses the Miko to check provided token over a new client-connection
- improved version-output
- admin-flag is not a string instead of a boolean

#### Config-Breaking

- Because of the new component, Sakura requires a new client-connection in its config

#### Database-Breaking

- The size of the status-field in most of the tables was changed
- fixed size of uuid-fields in database

#### Dataset-Breaking

- datasets are now always AES-256 encrypted with a key generated and stored in omamori

#### Checkpoint-Breaking

- checkpoints are now always AES-256 encrypted with a key generated and stored in omamori

### Added

- new component "Miko" for authentication
- new componentn "Ryokan" for storage
- new component "Sakura", which contains the core of the previous "Hanami"
- new component "Torii" as proxy to the sakura-hosts
- new component "Omamori" with a very simple AES-crypto backend to store and download secrets
- use shared storage in kubernetes-setup to share files between Ryokan and Sakura
- the new Miko-component provides the addresses of all components
- new basic dashboard written in Vue.js and Typescript
- added Dashboard to the kubernetes-setup
- endpoints to get the number of used cluster, datasets, checkpoints and secrets
- in the kuberentes-setup internal used keys were moved into kubernetes-secrets

### Changed

- use context-object, which includes token, public-addresses and insecure-flag in one object, to
    make the sdk-functions smaller and cleaner
- keys are internally handled as new object, to prevent them from being printed on the console by
    accident
- Dockerfiles:
    - split into multiple-files, where each build only its own binary and not all, to reduce the
        build-time in the CI
    - base-images are pinned by a hash now
    - switch from ubuntu to debian-slim as base image to reduce the size
- arm64 images are now build by a nativ arm-runner instead of cross-compiling
- renamed the "insecure_clients"-flag to "skip_tls_verification" on client-side
- restructured the documenation to have user, developer and deployer section
- use "map_err" in the rust-code to reduce the code-base and make the code more readable

### Fixed

- fixed miscalculation in the potential-overflow between sections, to fix massive accuracy problems
    in bigger tests
- fixed cleanup of temporary resources


## v0.9.0

**Release-Date**: 2025-08-24

- Renamed project from OpenSakura to Ainari
- Translated the rest of the C++-code into Rust

### BREAKING-CHANGES

#### Checkpoint-Breaking

- Because new core, the checkpoint-files have a complete new structure.

### Added

- central cluster-handler was added
- added rust fmt check to CI-pipeline
- added rust clippy check to CI-pipeline
- added version-endpoint to request the version of the server (updated python and go sdk and cli for
    the new endpoint)
- added config-flag to limit the number of used cpu-codes (default is 0, which means all threads are
    used)

### Changed

- refactored core into Rust-code
- block can trigger other blocks more indepentantly
- also some new concepts in the core as response to the behavior of Rust
- removed and forbid unsafe
- replace unwrap-functions outside of tests

### Fixed

- fixed randomly failing dataset-upload by adding a file-sync to ensure the data are written on disc
    before converting
- fixed commit-linter in CI, which was misconfigured

### Removed

- removed the `use_of_free_memory`-config (for now), because memory for the network is not
    pre-allocated anymore

## v0.8.0

**Release-Date**: 2025-06-10

Translated big parts of the program from C++ into Rust:

- REST-API endpoints
- Database-connection
- Config-file
- Cluster-Template-Parser
- Task-handling

### BREAKING-CHANGES

#### API-Breaking

- IDs of API-requests of now in the query-path instead of the body
- general changes, based on the new api-framework
- datasets are now uploaded over the REST-API instead of websockets
- OAuth-styling of token-requests for a more standardized styling and behaviour
- upload files of datasets via API-endpoint instead of websocket
- removed direct- and task-mode separation, because it is not necessary anymore the with the new
    architecture
- removed websocket-connections in general
- Allow the definition of multiple epochs in one single train-task
- Inputs of the CLI were in general updated by removing and changing a bunch of flags

#### Template-Breaking

- Added `;` to the end of the files of the templates

#### Database-Breaking

- new dataset-file-header, because of the better serialization-features of rust

#### Database-Breaking

- updated database-schemas in confext of the code-translation

#### Config-Breaking

- switched to toml-config
- some restructuring and changes, based on the new toml-format and the new Rust-implemenation

#### Temorarily removed (will be added in the future again)

- policies with roles for the endpoints (only admin and user at the moment)
- attaching projects to users
- visibility settings of resources
- central audit and error logs in the database

### Added

- New REST-API endpoint to interact directly with a cluster for training and requests

### Changed

- Direct-requests against the cluster can now be done in parallel to active tasks

## v0.7.0

**Release-Date**: 2025-03-19

### BREAKING-CHANGES

#### API-Breaking

- removed the Binary input option again
- functions of the python-sdk now returning a dict instead of a json-formated string
- added `created_by`, `updated_at`, `updated_by` and `deleted_by` to all endpoints, where the
    database was updated

#### Checkpoint-breaking

- updated core-structure for a cleaner communication between different hexagons
- merge connection-, neuron- and synapse-block into one block object
- updated section-processing for better input-handling especially for binary input data
- replaced the old split-process for sections to avoid loosing half of the trained section in the
    process
- dynamically link sections to connections in order to make memory usage more efficient
- net input can now also handle negative values as input

#### Template-Breaking

- removed the reductions-mode setting

#### Database-Breaking

- Added `task_uuid` to datasets
- Datasets, which are created as result form request-task, have now a random uuid instead of the
    uuid of the initial request-task
- replaced the old `creator_id` for users and projects
- added `created_by`, `updated_at`, `updated_by` and `deleted_by` to all relevant database-tables

### Added

- delete-all functions for all resources were added to the python-sdk
- function to wait for a task to be finished was added to the python-sdk
- a request-task with multiple output-hexagon generates now multiple datasets for each of them

### Changed

- the resize-process was updated to avoid the search-loop for a new free section
- updated ubuntu-version in docker-images to 24.04

### Fixed

- wrong return-code in one error-case of the create-train-task endpoint was fixed
- fixed offset in the output of the timeseries training from datasets
- download of dataset with a too big number of requested rows and offset was fixed to handle this
    cases correctly
- cluster where a hexagon has multiple possible next was not correct in path-finding

### Removed

- removed the remaining code of the old broken reduction-process, which doesn't really makes a
    difference with the current core

## v0.6.0

**Release-Date**: 2024-12-14

### BREAKING-CHANGES

#### API-Breaking

- the input definition for the tasks was changes to removed the naming restriction between
    dataset-column and hexagon-name
- the external REST-API endpoint to validate a token was removed and replaced by an internal
    function, which is used instead for all incoming api-requests
- changed password to passphrase, which is now required to be base64 encoded

#### Checkpoint-breaking

- added axons to be able to connect hexagons of the entire cluster with each other
- the synapse-block-links were moved into its own vector for cleaner separation and better sizes of
    the objects within the memory

#### Template-Breaking

- removed `target`-keyword from cluster-templates
- removed number of nodes from inputs and outputs from the cluster-templates

#### Database-Breaking

- the base64-representation of the passphrases is now used for the pw-hash inside the database,
    which makes all old hashes in the database invalid

### Added

- added new workaround to be able to handle binary input-data
- added new output-modi to provide more output-options to combine multiple outputs bitwise into a
    bigger value
- added metrics for number of blocks and number of sections to cluster get output

### Changed

- renamed repo from `Sakura` to `Ainari`
- tls-termination in kubernetes setup was moved from the ingress into a container within the same
    pod like the sakura-process
- number of input- and output-neurons now scales with the given data, so defining them hard inside
    of the cluster-template is not longer necessary
- moved converting user-context from the endpoints to a central position to avoid unnecessary
    redundant code
- moved cluster io-functions internally into the processing and backpropagarion files for the
    cpu-code
- item-buffer was internally changed to be more compatible for further attempts of GPU-support
- made internal processing more generic, to have the same worker-workflow for all coming backends
- use debug builds with ASan-check for tests of the CI (unit-, functional-, memory-leak-, sdk-api-
    and cli-api-tests)
- default-values for initial admin-credentials and token-key were removed from the helm-chart and
    are now marked as required
- synapse-tolerance was changed to static values

### Fixed

- fixed memory-leak in DataSetFileHandle
- fixed memory violations found by the new added ASan-memory-check
- some cases of invalid http-requests had returned an 200 reponse with empty body, which was fixed
- changed token-key in helm-chart from configmap to secret
- fixed memory-corruption in cluster-resize, because a pointer was used after free
- fixed missing drawio-images in documentation when generating in CI
- fixed random crash, which can appear while creating checkpoints
- when making a request over direct-io but the output is empty, there was no response and the
    connection got stuck, which was fixed
- when using direct-io right from the beginning to train a cluster, the cluster remained empty,
    which was fixed

### Removed

- the ansible-playbook was moved ot the archive and removed from the documentation and CI

## v0.5.0

**Release-Date**: 2024-08-11

### BREAKING-CHANGES

#### API-breaking

- tasks were updated to a more generic way
- request-results were removed from the databases and api, because results are now also stored as
    data-sets again
- renamed REST-API endpoints after removing the dashboard, because there is no separation between
    dashboard and commands anymore
- added version-numbers to the REST-API endpoints

#### Checkpoint-Breaking

- number of neurons per brick now grows dynamically and doesn't have to be defined in the
    cluster-templates anymore
- changed output-bricks to modifiy the size of the output-brick independently from the number of
    output-neurons
- updated buffer in clusters to remove the old byte-arrays
- new implementation for the checkpoints for the new data-structure of the clusters and for more and
    better error-handling
- header of checkpoint-files was changed from 512 byte to 4096 byte to have more space for
    additional configs

#### Dataset-Breaking

- new implementation for the datasets for a more generic handling of data and read-function to allow
    get specific sections from the data-set file
- header of dataset--files was changed from 512 byte to 4096 byte to have more space for additional
    configs

#### Template-Breaking

- cluster-templates were modified for the new dynamic neuron-allocation and the new output
- renamed bricks into hexagons

#### Database-Breaking

- database-tables now have a `created_at`-timestamp for the entry
- entries of the database-tables are now deleted anymore, but instead are only marked as deleted
    with a `deleted_at`-timestamp

### Added

- added base64-type database-entries to easier store and get more complex strings from the database
- added documentation of the CLI-commands
- added function to download content of datasets
- added flag to the CLI to get every output as json-string
- added flag to the CLI to disable the TLS-check, when necessary
- database-tables now have proper functions to add and get structs from/to the database instead of
    only json-objects, which makes the code more explizit
- added new approach for time-series for input-data of csv-files
- added unit-tests for:
    - clusters
    - ckeckpoint create and restore
    - data-sets read and write
    - all database-tables
- improved CI-pipeline:
    - added commit-linter
    - added check for binary executables within the commited code
    - added secret-scan
    - build, use and upload helm-package
    - build, use and upload python-package of sdk
    - build, use and upload client
    - added CLI tests
    - automatic versioning of python- and helm-package
    - added compile-tests for different C++ compiler
    - added sdk-api-test with different Python versions
    - added integration-tests with different Kubernetes versions
    - added CodeQL-check as additional workflow
    - added OpenSSF-checks as additional workflow
- added dependabot-bot to repository

### Changed

- datasets are now streamed internally and not fully loaded into the memory anymore, when creating a
    task, which is a massive reductions in the memory-consumption
- the registration of new endpoints within the code were updated by removing old leftovers
- the registration of new database-columns within the code were updated to look like the style of
    config-registrations and so on
- internal handling of tasks was updated for cleaner code
- endpoint to list projects of a user, were moved within the code
- renamed src-subdirectory `Sakura` to `sakura` to be more consistent to the rest
- split CUDA-kernel into multiple files
- replace the json submodule by the apt-package

### Fixed

- fixed build of ARM64 docker-images, where were completely broken...
- fixed compiling of the C++ code under Ubuntu 24.04
- fixed csv-upload in python-sdk-lib
- fixed a value-limitation of 16bit, where it was not necessary
- fixed multiple commands within the CLI while adding automatic tests to the CI-pipeline
- fixed security-issues found by the new added CodeQL:
    - tls-check in CLI is not disabled be default anymore
    - fixed clear-text-logging of the password-input in the CLI
    - fixed a range-check in a for-loop within the backend

### Removed

- the `common`-directory in Sakura was removed and most of the functions were moved to the
    `ainari_common`-lib
- disabled CUDA-kernel, because at the moment it doesn't brings a performance increasement, but only
    slows down the development (will be added in the future again, after finding a better use-case
    for the GPU)
- disabled dashboard and moved it to the archive subdirectory (will be added in the future again,
    after a complete refactoring of the code)
- removed old OpenCL-kernel

## v0.4.1

**Release-Date**: 2024-03-25

### Added

- provide docker-images also for arm64 architecture
- new steps were added to the CI-pipeline:
    - added automatic build and push of amd64 and arm64 docker-images to docker hub
    - added automatic build and push for the documentation to docker hub
    - added SDK-API-Test
    - added integration-tests for kubernetes- and ansible-setup with amd64 docker-images
    - added flake8 to lint python-code
    - added ansible-lint to lint ansible-code

### Changed

- reduce cpu usage in idle state by blocking inactive threads
- use [earthly](https://github.com/earthly/earthly) as new build-script and replace old pre-build
    docker-images in CI
- use random instead of static salt-value for password-hashes
- websocket-connections in SDK use now async-functions

### Fixed

- fixed linting-errors in python- and ansbile-scripts
- fixes to run code in virtual machines, where reading system information had broke the setup

## v0.4.0

**Release-Date**: 2024-01-21

### BREAKING-CHANGES

#### Checkpoint-Breaking

- Complete restructure of the core to improve the performance of the CUDA-kernel by enabling more
    capabilities for parallel processing.
- Synapse-blocks are not limited to a single cluster-scoped buffer, but instead are stored in a
    global buffer, which is shared by multiple cluster.
- The number of used synapse-blocks is now independed from the number of neuron-blocks of a brick.
    They scale now better over time. This way the number of neurons in the clsuter-template are only
    a maximum value. This way it is easier to too high values in the cluster-template are no
    pain-point anymore.

#### API-Breaking

- removed c++ version of the SDK

### Added

- multi-threading, so now multiple cpu-threads can process the same cluster at the same time
- new endpoint to list logical hosts (cpu's and gpu's)
- new endpoint to move a cluster between cpu and gpu
- re-added the spiking neural network-feature for future testing-purpose
- re-added a connection-distance of more the one for future testing-purpose
- python version of the SDK
- basic cli-client in go
- new entry in config to define a location for temporary files while uploading
- new cleanup-loop for tempfiles, which deleted incative temporary files after a certain amount of
    time, to remove file of a broken upload-process
- the reduction-process was re-added to limit the amount of used memory while learning.

### Changed

- physical host is now separated into logical hosts (a cpu and a gpu are handled as 2 different
    logical hosts)
- replaced old api-test-tool by a new python-script, which use and test the new python version of
    the SDK
- moved from `qmake` to `cmake` as build-tool for the c++ code

### Removed

- removed GET-requests from audit-log
- removed c++ version of the SDK

## v0.3.3

**Release-Date**: 2023-11-17

### Fixed

- fixed broken login to dashboard
- fixed broken internal error-log and the error-log API-endpoint

## v0.3.2

**Release-Date**: 2023-11-10

### Added

- basic Ansible-playbook was added in order to deploy the project without kubernetes
- in kubernetes-setup:
    - now use cert-manager to generate certificates
    - ingress was added for ssl-termination of https-connections
    - persistent volume was added to persist data like database within the kuberntes-setup
    - node label was added to define the node, where sakura should be deployed by kubernetes
- `clang-format` file was added with a git pre-commit hook
- `clang-format` check and basic `cppcheck` were added to the ci-pipeline
- first contribution-guide and code-styling guide was added
- example-configs for testing purpose and guide to setup local test-environment
- at start there is now a check if the directories for the checkpoints and dataset, defined by the
    config, even exist

### Fixed

- fixed compile-error when trying to build on ARM64 architecture
- fixed compile-error in cude-code with the standard nvidia-toolkit in ubuntu 22.04
- fixed broken json-strings in javascript-sdk
- fixed false error response-codes in API

### Changed

- moved old readme files into the normal documentation
- use clang++ instead of g++ as compiler
- non-critical API-errors, like for example a 404 (not found) when searching for an unknown id,
    doesn't produce an internal error-output anymore

### Removed

- ssl-termination was removed from backend-API, because it will be done by another service in front
    of the API, like nginx

## v0.3.1

**Release-Date**: 2023-09-24

### Changed

- replaced json-parser by third-party library https://github.com/nlohmann/json
- updated internal registration of config-values
- updated internal registration of cli-arguments

### Fixed

- fixed bug in synapse-segmentation, which had impact in samller tests

### Removed

- Removed unused and deprecated checkpoint create and finalize endpoints

## v0.3.0

**Release-Date**: 2023-09-05

### BREAKING-CHANGES

#### All breaking

- Move the entire project from a micro-service architecture to a more monolithic architecture with
    only one executable but still multiple libraries, to reduce unnecessary complexity and increase
    performance and reliability of the program. Also it makes the developing process easier and
    faster, with is necessary in regard of my limited time-resources.
- Removed entire segment-layer between the clusters and bricks from core structure. This layer was
    originally intended for the separation of multiple threads, but now there is another strategy
    planed

#### API-Breaking

- REST-API endpoint for the generation of the documentation was removed
- Renamed `snapshot` to `checkpoint` and `learn` to `train`

#### Database-Breaking

- fixed sizes of some database-columns for user- and project-id's

#### Checkpoint-Breaking

- Bigger rework of the core structs to get rid of the update-positions struct

### Added

- documentation of config-entries and database-schemas can now also be generated as
    marddown-documents
- error-codes are now also written into the REST-API documentation
- new config-entry to enable the extremely experimental CUDA-processing
- more then one thread is now created for the core-processing, to be able to process multiple
    clusters in parallel
- the CUDA-version now also works with Checkpoints (create and read)

### Changed

- Rename repository/project from `Sakura-AI` to `Sakura`
- Renamed libraries to `ainari_...` and namespaces of the libraries to `Sakura`, because the
    originally naming and structure was from the time, when they were separate repositores and
    desired also for other projects. The new naming makes the names shorter and easier.
- replace custom jwt lib by `jwt-cpp` (https://github.com/Thalhammer/jwt-cpp)
- REST-API documentation is now generated as OpenAPI-specification and added to the documentation
    via swagger-ui
- merged networking-libraries in context of the renaming
- config-handler was internally restructured for the new generator of the config-documentation
- registration of fields in API-endpoints was updated for cleaner code
- Button in dashboard for the geneartion of the Documentation was removed and is now done by a new
    CLI flag.
- merged entire code into one single docker-image
- better segmentation of the synapses

### Fixed

- solved all compiler-warnings (disabled libraries not included)
- fixed stupid memory leaks in API and task-handling
- fixed handling in database-requests to separate correctly between an internal-error and a
    not-found to give the correct HTTP response to the user
- after a restart of the backend, all clusters are not removed from database at the start to avoid
    broken clusters, because cluster are in-memory and don't survive a restart
- positioning of header-texts in dashboard was fixed

### Removed

- Removed OpenCL-kernel for the moment. The CUDA-variant is enough for testing and easier to update.

## v0.2.0

**Release-Date**: 2023-03-15

### Breaking-Changes

#### API-Breaking

- use now custom syntax for cluster- and segment-templates instead of json
- use protobuf-messages to send payload of files
- merge endpoints to create train- and request-tasks for csv- and mnist-files into one endpoint
- creating a task doesn't require the explicit selecting of the data-set type. This is now read from
    the data-set metadata

#### Checkpoint-Breaking

- changed internal data-structure of the core in order to make GPU-support possible without
    race-conditions

### Changed

- **merged all repositories (source-code, documentation, build, deploy) into this main-repository
    here**
- made token-key and registry in helm-chart configurable
- made token expire-time configurable in Misaki
- core-internal renamings of structs and functions
- use dropdown-menu instead of single buttons in table-entries within the dashboard
- use nested namespaces in sakura- and sakura-layer
- changed a huge amount of map-iterators to c++17 style

### Added

- Added experimental GPU-support with CUDA and OpenCL (per default hard in source-code disbabled at
    the moment)
- internal tokens requestable form Misaki
- API-endpoints and database-table to request logs with page-selector
- print audit-logs in dashboard

### Fixed

- fix random breaks of the websocket under high load in the Miko
- fixed memory-corruption in segment-header of the clusters in Kyouko
- solved uninitialized warning in item-buffer
- fixed stupid memory-leak when sending internal messages

### Removed

- Removed additional namespaces of the libraries in the common-layer
- Disabled reduction-process of the neural-networkds for the moment.

## v0.1.0

**Release-Date**: 2022-10-18

### Added

- First experimental prototype version with **very basic implementation** of following features:
    - first incomplete implementation of the core-concept of a dynamic network with:
        - creates connections while learning
        - has nearly no upper limit for inputs
    - capable to train MNIST-Datasets and basic CSV-files
    - creating neuronal networks based on templates in json-format
    - authorization with username + password and JWT-token
    - creating multiple user and multiple projects in one system
    - basic role-system
    - automatic creation of REST-API-documentation in PDF-, RST- or Markdown-format
    - creating checkpoints of neuronal networks and restore them again
    - thread-binding for all components for more optimal usage of the CPU
    - PoC to change CPU-frequency based on load
    - measuring of power consumption, thermal production and frequency of the CPU
    - Dashboard with HTML, Javasript and CSS with rendering on client-side
    - sdk-library in C++ and Javascript (incomplete)
    - Build-scripts to build docker-images for all components
    - basic Helm-chart to deploy all components on a kubernetes

### Repositories

| Repository-Name                  | Version-Tag | Download-Path                                                    |
| -------------------------------- | ----------- | ---------------------------------------------------------------- |
| Sakura-AI-Documentation          | v0.1.0      | https://github.com/kitsudaiki/Sakura-AI-Documentation.git        |
| Sakura-AI-Dockerbuilder          | v0.1.0      | https://github.com/kitsudaiki/Sakura-AI-Dockerbuilder.git        |
| Sakura-AI-Dashboard              | v0.2.0      | https://github.com/kitsudaiki/Sakura-AI-Dashboard.git            |
| Sakura-AI-Dashboard-Dependencies | v0.1.0      | https://github.com/kitsudaiki/anamiAI-Dashboard-Dependencies.git |
| Sakura-AI-K8s                    | v0.1.0      | https://github.com/kitsudaiki/Sakura-AI-K8s.git                  |
| libSakuraAiSdk                   | v0.4.0      | https://github.com/kitsudaiki/libSakuraAiSdk.git                 |
| KyoukoMind                       | v0.9.1      | https://github.com/kitsudaiki/KyoukoMind.git                     |
| MisakiGuard                      | v0.3.0      | https://github.com/kitsudaiki/MisakiGuard.git                    |
| ShioriArchive                    | v0.4.0      | https://github.com/kitsudaiki/ShioriArchive.git                  |
| AzukiHeart                       | v0.3.1      | https://github.com/kitsudaiki/AzukiHeart.git                     |
| ToriiGateway                     | v0.7.0      | https://github.com/kitsudaiki/ToriiGateway.git                   |
| TsugumiTester                    | v0.4.0      | https://github.com/kitsudaiki/TsugumiTester.git                  |
| libAzukiHeart                    | v0.3.0      | https://github.com/kitsudaiki/libAzukiHeart.git                  |
| libMisakiGuard                   | v0.2.0      | https://github.com/kitsudaiki/libMisakiGuard.git                 |
| ibShioriArchive                  | v0.3.0      | https://github.com/kitsudaiki/ibShioriArchive.git                |
| libKitsunemimiSakuraMessages     | v0.1.0      | https://github.com/kitsudaiki/libKitsunemimiSakuraMessages.git   |
| libKitsunemimiSakuraNetwork      | v0.5.0      | https://github.com/kitsudaiki/libKitsunemimiSakuraNetwork.git    |
| libKitsunemimiSakuraPolicies     | v0.2.0      | https://github.com/kitsudaiki/libKitsunemimiSakuraPolicies.git   |
| libKitsunemimiSakuraEndpoints    | v0.2.0      | https://github.com/kitsudaiki/libKitsunemimiSakuraEndpoints.git  |
| libKitsunemimiSakuraDatabase     | v0.4.0      | https://github.com/kitsudaiki/libKitsunemimiSakuraDatabase.git   |
| libKitsunemimiSakuraCommon       | v0.3.0      | https://github.com/kitsudaiki/libKitsunemimiSakuraCommon.git     |
| libKitsunemimiSakuraNetwork      | v0.9.0      | https://github.com/kitsudaiki/libKitsunemimiSakuraNetwork.git    |
| libKitsunemimiSakuraLang         | v0.13.0     | https://github.com/kitsudaiki/libKitsunemimiSakuraLang.git       |
| libKitsunemimiSakuraDatabase     | v0.6.1      | https://github.com/kitsudaiki/libKitsunemimiSakuraDatabase.git   |
| libKitsunemimiSakuraHardware     | v0.2.0      | https://github.com/kitsudaiki/libKitsunemimiSakuraHardware.git   |
| libKitsunemimiArgs               | v0.5.0      | https://github.com/kitsudaiki/libKitsunemimiArgs.git             |
| libKitsunemimiConfig             | v0.5.0      | https://github.com/kitsudaiki/libKitsunemimiConfig.git           |
| libKitsunemimiCrypto             | v0.3.0      | https://github.com/kitsudaiki/libKitsunemimiCrypto.git           |
| libKitsunemimiCpu                | v0.4.1      | https://github.com/kitsudaiki/libKitsunemimiCpu.git              |
| libKitsunemimiJwt                | v0.5.1      | https://github.com/kitsudaiki/libKitsunemimiJwt.git              |
| libKitsunemimiSqlite             | v0.4.0      | https://github.com/kitsudaiki/libKitsunemimiSqlite.git           |
| libKitsunemimiJson               | v0.12.0     | https://github.com/kitsudaiki/libKitsunemimiJson.git             |
| libKitsunemimiJinja2             | v0.10.0     | https://github.com/kitsudaiki/libKitsunemimiJinja2.git           |
| libKitsunemimiIni                | v0.6.0      | https://github.com/kitsudaiki/libKitsunemimiIni.git              |
| libKitsunemimiNetwork            | v0.9.0      | https://github.com/kitsudaiki/libKitsunemimiNetwork.git          |
| libKitsunemimiCommon             | v0.27.1     | https://github.com/kitsudaiki/libKitsunemimiCommon.git           |
