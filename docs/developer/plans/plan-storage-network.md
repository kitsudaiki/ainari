# Plan: Storage network for the volumes

The sakura-hosts mount the NFS-exports of the onsen-hosts at the moment over the pod-network:
neko runs in the pod of sakura and onsen reports the address of its node (`status.hostIP`). This
plan moves the traffic of the volumes into a **storage network** of its own, in the same way as
the [underlay](../../deployer/installation/network_overview.md) separates the tenant traffic of
the gateways from the pod-network.

## 1. Requirements

| #   | Requirement                                                                                     |
| --- | ----------------------------------------------------------------------------------------------- |
| R1  | The traffic of the volumes (NFS) doesn't run through the pod-network.                           |
| R2  | Every sakura-host and every onsen-host with volumes has a dedicated interface in the storage network. |
| R3  | The storage network is required, as soon as the volumes are enabled (no pod-network fallback). |
| R4  | The local test-setups (docker-compose, vagrant) create the storage network and the interfaces. |

## 2. Decisions

| Topic                | Decision |
| -------------------- | -------- |
| Sakura-side          | Like the underlay: the interface of the storage network is moved from the outside into the pod of sakura, as `storage0` (`sakura.storageNetwork.iface`, `volumes.storage_iface` of sakura). Neko shares the network-namespace of the pod, so its NFS-mounts use this interface. Sakura waits for the interface and its address at its start, before it registers at hanami, like `start_torii.sh` waits for the underlay. |
| Neko                 | Neko stays a pure root-wrapper without logic of its own. It only gets the allow-list rules, which the cleanup of sakura needs: `losetup --list --noheadings --raw --output NAME,BACK-MAJ:MIN` and `umount --force --lazy <mount-point>`. |
| Onsen-side           | The kernel-NFS-server stays on the onsen-host and is configured by the deployer, so a restart of the onsen-pod doesn't interrupt the I/O of the volumes. The interface of the storage network stays in the namespace of the host. `nfsd` only listens on the storage-address (`/etc/nfs.conf`, `[nfsd] host=`) and the export is only allowed for the subnet of the storage network. |
| Address of an onsen  | The CRD gets a map node-name → storage-address (`onsen.backend.local.storageAddresses`). The onsen-pod gets its node-name over the downward-api (`spec.nodeName`) and puts the address of its node into its config as `nfs_server`, when it starts. A node without entry lets the onsen fail at the start with a clear message. |
| Removed              | `onsen.backend.local.nfsServer` and the fallback to `status.hostIP` are removed (prototype, no conversion). |
| Validation           | CEL-rule: if `onsen.backend.local.nfsExport` is set, `sakura.storageNetwork.iface` and `onsen.backend.local.storageAddresses` are required. |
| MTU                  | 1500 by default. The storage network carries no overlay, so it needs no bigger MTU. Jumbo frames are the decision of the deployer. |
| kind                 | The kind-setup has no volumes at the moment, so it gets no storage network. |
| Mounts in the pod    | A NFS-mount keeps the network-namespace of the pod alive, after the pod is gone. In vagrant the physical interface is moved into the pod, so it would be trapped in this namespace and never come back to the host. Sakura therefore releases the stale volumes (LUKS-mappings, loop-devices, NFS-mounts) below `volumes.mount_path` at its start over neko, before it waits for the interface (see step S2). |
| When to clean up     | Only at the start of sakura and only, if it runs in another network-namespace than the one, in which the existing mounts were created. Sakura stores the id of `/proc/self/ns/net` in `<local_vm_storage_path>/volume_mounts_netns`. A restart of the container keeps the namespace, so the LUKS-mappings stay open and the VMs with volumes are started again without the key, like before. A new pod releases them, because their NFS-mounts belong to the old namespace, and these VMs are marked as stopped. There is no cleanup on `SIGTERM`, so neko needs no special order of shutdown. |

## 3. Changes

### 3.1 Operator (`deploy/operator`)

- `api/v1alpha1/ainari_types.go`:
    - `SakuraSpec.StorageNetwork` with `Iface` (name within the pod, e.g. `storage0`)
    - `OnsenLocalBackendSpec.StorageAddresses map[string]string` (node-name → IPv4), `NFSServer`
      removed
    - CEL-rule of R3, regenerated deepcopy and CRD (`make manifests generate`)
- `internal/render/sakura.go`, `templates/sakura.toml`: `volumes.storage_iface` of sakura and a
  startup-probe, because sakura waits for the interface
- `internal/render/onsen.go`, `templates/onsen.toml`: `NODE_NAME` over the downward-api, the map as
  file of the config-map, `@STORAGE_ADDRESS@` instead of `@NODE_IP@` in the start-command
- `render_test.go`: tests of the new env, the address-lookup and the validation
- `config/samples`, `deploy/zarf/ainari.yaml`: new fields, where volumes are enabled

### 3.2 Sakura and neko (`src/binaries/sakura`, `src/binaries/neko`)

- sakura, config `volumes.storage_iface`: wait for this interface with an IPv4-address at the start
  (route in `/proc/net/route`), before the registration at hanami
- sakura, start: compare the network-namespace with `volume_mounts_netns` and release the stale
  volumes below `volumes.mount_path`, if it differs (LUKS-mappings, loop-devices, NFS-mounts, lazy
  and forced, because their server or network may be gone). Mappings, which are still in use, are
  kept. Neko is only connected, if there is something to release.
- neko: the two allow-list rules of the cleanup, nothing else

### 3.3 docker-compose / local stack

- new docker-network `ainari-storage` (`172.32.0.0/24`)
- `nfs` only in `ainari-storage` (`172.32.0.12`), not in `ainari-net` anymore
- `torii-vmm-netns` and `torii-vmm-2-netns` (namespace of sakura and neko) get `storage0`
  (`172.32.0.20`, `172.32.0.21`)
- `testing/local_stack/configs/onsen.toml`: `nfs_server = "172.32.0.12"`

### 3.4 Vagrant (`testing/vagrant`)

- `Vagrantfile`: libvirt-network `ainari-vagrant-storage` (`192.168.58.0/24`):
    - `ainari-onsen` `.17`, `ainari-onsen-2` `.18`, configured on the host
    - `ainari-sakura-1` `.12`, `ainari-sakura-2` `.13`, `auto_config: false` with fixed mac, like
      the underlay
- `files/ainari-underlay.sh` becomes the generic `files/ainari-pod-iface.sh` and runs as template
  service `ainari-pod-iface@underlay` and `ainari-pod-iface@storage` with
  `/etc/default/ainari-pod-iface-<name>`
- `playbook.yaml`: `nfsd` only on the storage-address, export only to `192.168.58.0/24`
- `ainari.yaml`: `sakura.storageNetwork.iface: storage0`, `storageAddresses` of both onsen-nodes

### 3.5 Documentation

- `docs/deployer/installation/kubernetes_installation.md`: section "Storage network" beside
  "Underlay" (interface in the sakura-pods, nfsd on the onsen-hosts, address-map)
- `docs/deployer/installation/network_overview.md`: storage network in the overview
- `docs/deployer/config/onsen_config.md`: `nfs_server` is the storage-address
- `docs/developer/local_testing/local_testing.md`: row "Network of the volumes" in the table
- `docs/developer/local_testing/vagrant_setup.md`, `testing/vagrant/Readme.md`: addresses and the
  new libvirt-network
- `docs/developer/test_guide.md`: check, that NFS only crosses the storage network
- `docs/home/security_concpets.md`: NFS only in the storage network
- `docs/img/architecture_overview*.svg/.jpg`: storage network
- `CHANGELOG.md` in every step

## 4. Steps

Every step is reviewed and committed before the next one starts.

| #  | Content                                                                                  | Done when |
| -- | ---------------------------------------------------------------------------------------- | --------- |
| S1 | docker-compose: network `ainari-storage`, `nfs` and the namespaces of sakura in it, `onsen.toml`; docs of the local stack and the tcpdump-check in the test-guide | suite `volumes` of `testing/ainari_test` passes, `tcpdump` sees NFS only on the bridge of `ainari-storage` |
| S2 | sakura: wait for the interface, cleanup of the stale volumes at the start in a new network-namespace; neko: allow-list rules of the cleanup | unit-tests of the cleanup and the rules; local stack: restart of `sakura` keeps the VM with a volume running |
| S3 | operator: CRD, render, tests, samples, zarf; `kubernetes_installation.md`, `onsen_config.md` | `go test ./...` of the operator, `make manifests generate` without diff |
| S4 | vagrant: libvirt-network, generic pod-interface-script, NFS-server, `ainari.yaml`; vagrant-docs | volume-VM on `ainari-sakura-1`, live migration to `ainari-sakura-2`, deletion of a sakura-pod: the new pod gets the interface again |
| S5 | `network_overview.md`, `security_concpets.md`, architecture-graphics | `make lint-docs` |

## 5. Open points

- Kind gets no storage network, as long as it has no volumes. Volumes in kind would need an
  NFS-server within the node and the bridge-approach of `testing/kind/ainari-underlay.sh`.
- A sakura-pod, which is deleted and never recreated on its node, leaves its NFS-mounts and with
  them the interface in the old network-namespace, until the next sakura-pod starts on this node.
- A separate storage network per onsen-host-group (e.g. for the Ceph-backend of
  [onsen_ceph_backend_plan.md](onsen_ceph_backend_plan.md)) is not part of this plan.
