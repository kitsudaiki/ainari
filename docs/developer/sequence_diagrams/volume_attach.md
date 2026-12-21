# Attachment of a volume

A volume is a network-disk of a virtual machine, which is stored by an onsen-host and opened by
the sakura-host of the virtual machine. It is always LUKS-encrypted on the sakura-host, so onsen
and the storage only see cipher-text.

## Components

- **ryokan**: owns the volumes and their states, so a volume is attached by at most one virtual
  machine (`AVAILABLE` → `ATTACHING` → `IN_USE`).
- **onsen**: stores the file of the volume and tells, how it is reached (`VolumeConnection`, NFS
  for the local backend).
- **omamori**: stores the secret of the volume, which is the passphrase of LUKS.
- **sakura**: attaches the volume in ryokan and opens it as root-disk of the virtual machine.
- **neko**: the root-wrapper of sakura, which executes the privileged commands of its allow-list.
  The key of LUKS is only given over stdin.

## Creation of a virtual machine with a new volume

The client creates the volume first, reserves the virtual machine with `disk_type` `VOLUME` and
creates it with the volume. The steps on the sakura-host run within the create-task.

```mermaid
sequenceDiagram
    actor C as client
    participant R as ryokan
    participant O as onsen
    participant H as hanami
    participant S as sakura
    participant K as omamori
    participant N as neko

    C->>R: POST /volume {name, size}
    R->>K: generate secret
    R->>O: POST /volume/internal {backend_id, size}
    R-->>C: volume (AVAILABLE)
    C->>H: POST /virtual_machine {disk_type: VOLUME}
    C->>S: POST /virtual_machine/{uuid} {volume_uuid, image_uuid}
    S->>R: GET /volume/{uuid}/internal (AVAILABLE, same project)
    Note over S: create-task
    S->>R: POST /volume/{uuid}/attach/internal (ATTACHING)
    R->>O: GET /volume/{backend_id}/connection/internal
    R-->>S: connection, secret_uuid, is_initialized
    S->>K: payload of the secret
    S->>N: mount -t nfs4 <server>:<export>
    S->>N: losetup --direct-io=on --find --show <file>
    S->>N: cryptsetup isLuks / luksFormat (only a new volume)
    S->>N: cryptsetup open --key-file=- (key over stdin)
    S->>N: chown of /dev/mapper/ainari-vol-<backend_id>
    S->>S: qemu-img convert of the image into the mapping
    S->>R: POST /volume/{uuid}/attached/internal {initialized: true} (IN_USE)
    S->>S: boot the virtual machine with the mapping (direct-io)
```

## Detachment

The deletion of the virtual machine closes the volume in the opposite order and detaches it in
ryokan. The volume stays and is `AVAILABLE` again. If the detachment in ryokan fails, the entry
of the virtual machine stays, so the task can be repeated.

```mermaid
sequenceDiagram
    participant S as sakura
    participant N as neko
    participant R as ryokan

    S->>S: stop the virtual machine
    S->>N: cryptsetup close ainari-vol-<backend_id>
    S->>N: losetup --detach <loop-device>
    S->>N: umount, when no volume of the onsen-host is open anymore
    S->>R: POST /volume/{uuid}/detach/internal (AVAILABLE)
    S->>S: remove the entry of the virtual machine
```
