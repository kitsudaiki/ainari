# Sakura

The config is read from `/etc/ainari/sakura.toml`. The path can be overwritten with the
environment-variable `CONFIG_FILE`.

## Options

### Root Configuration

| Parameter               | Type    | Default    | Description                                                                                        |
| ----------------------- | ------- | ---------- | -------------------------------------------------------------------------------------------------- |
| `debug`                 | boolean | _required_ | Enables debug mode for detailed logging and troubleshooting.                                       |
| `log_type` | string | `"stdout"` | Target of the logs: `"stdout"` or `"log_file"`. |
| `log_path` | string | `"/var/log/"` | Directory of the log-file `<service>.log`, if `log_type` is `"log_file"`. |
| `skip_tls_verification` | boolean | `false`    | Set true to skip validation of https-connections, for example in case of self-singed certificates. |
| `address`               | string  | _required_ | Address of the sakura-host itself, where it can be reached from hanami and torii.                  |
| `external_address`      | string  | -          | Address of the external api of the sakura-host, which the proxies of torii forward to. The proxies don't terminate tls, so the clients get its certificate, which has to be valid for `*.<proxy.domain>` of torii. The internal endpoints are not reachable over it. If not set, `address` is used. |

### `api` Configuration

| Parameter       | Type    | Default    | Description                         |
| --------------- | ------- | ---------- | ----------------------------------- |
| `public_ip`     | string  | _required_ | IP address for public API access.   |
| `public_port`   | integer | _required_ | Port for public API access.         |
| `internal_ip`   | string  | _required_ | IP address for internal API access. |
| `internal_port` | integer | _required_ | Port for internal API access.       |

### `database` Configuration

| Parameter   | Type   | Default    | Description                |
| ----------- | ------ | ---------- | -------------------------- |
| `file_path` | string | _required_ | Path to the database file. |

### `miko` Configuration

| Parameter | Type   | Default    | Description                                                                                                                                                                |
| --------- | ------ | ---------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `address` | string | _required_ | Internal address of the [Miko](miko_config.md) service (its internal port). The tokens are verified with its keys and its revocation-state, which is only reachable there. |

### `processing` Configuration

| Parameter               | Type    | Default | Description                                                                 |
| ----------------------- | ------- | ------- | --------------------------------------------------------------------------- |
| `max_number_of_threads` | integer | `0`     | Maximum number of threads for processing. A value of 0 means no limitation. |

### `storage` Configuration

| Parameter               | Type   | Default    | Description                                                  |
| ----------------------- | ------ | ---------- | ------------------------------------------------------------ |
| `local_vm_storage_path` | string | _required_ | Directory where the files of the virtual machines are stored. |
| `tempfile_location`     | string | _required_ | Directory where temporary files will be stored.              |

### `host` Configuration

Resources, which are reserved for the host itself, for example for the operating-system. They are
subtracted from the resources of the host, before these are reported to hanami, so they are not
available for virtual machines. The whole section is optional.

| Parameter         | Type    | Default | Description                                  |
| ----------------- | ------- | ------- | -------------------------------------------- |
| `reserved_cores`  | integer | `0`     | Number of cpu-threads reserved for the host. |
| `reserved_memory` | integer | `0`     | Memory in MiB reserved for the host.         |
| `reserved_disk`   | integer | `0`     | Disk-space in GiB reserved for the host.     |

### `hypervisor` Configuration

The hypervisor, which runs the virtual machines. The whole section is optional.

| Parameter       | Type   | Default                             | Description                                       |
| --------------- | ------ | ----------------------------------- | ------------------------------------------------- |
| `binary_path`   | string | `"/usr/local/bin/cloud-hypervisor"` | Path of the cloud-hypervisor binary.              |
| `firmware_path` | string | `"/usr/local/share/CLOUDHV.fd"`     | Path of the firmware, which boots the virtual machines. |

### `volumes` Configuration

Volumes, which are stored by the onsen-hosts and used as root-disk of the virtual machines. The
privileged steps, like the NFS-mount, the loop-device and LUKS, are executed by the
[neko](neko_config.md), so sakura itself stays unprivileged. The whole section is optional.

- At its start, sakura releases the stale volumes of a previous pod over neko: the LUKS-mappings,
  loop-devices and NFS-mounts below `mount_path`. A NFS-mount would otherwise keep the
  network-namespace of the gone pod alive, together with the interface of the storage network.
- This only happens, if sakura runs in another network-namespace than the one of the existing
  mounts, which it stores in `<local_vm_storage_path>/volume_mounts_netns`. After a restart of only
  the container, the mappings stay open and the virtual machines with a volume are started again.
- Afterwards sakura waits for `storage_iface` and its IPv4-address, before it registers at hanami.

| Parameter          | Type   | Default                            | Description                                                                                       |
| ------------------ | ------ | ---------------------------------- | ------------------------------------------------------------------------------------------------- |
| `mount_path`       | string | `"/var/lib/ainari/sakura/volumes"` | Directory, below which the NFS-exports of the onsen-hosts are mounted. It has to be the same as `NEKO_VOLUME_PATH` of the neko and its mounts have to be visible to sakura. |
| `neko_socket_path` | string | `"/run/ainari/neko/neko.sock"`     | Unix-socket of the neko.                                                                          |
| `storage_iface`    | string | –                                  | Interface of the storage network, over which the NFS-exports are mounted. Sakura waits for it at its start. |

## Example

!!! info

    example config-file can be found in the repository under `example_configs/ainari/`

```toml
--8<-- "example_configs/ainari/sakura.toml"
```
