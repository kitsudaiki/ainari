# Compute

The ssh public keys, vm-types and virtual machines, together with the tasks and snapshots of the
virtual machines. The login and the general behaviour of the CLI and the SDK are described in [CLI
and SDK](cli_sdk_docu.md).

## Public keys

ssh-public-keys, which are deployed into virtual machines for the default-user of the image.

=== "CLI"

    ```bash
    ainarictl public_key upload -k <PUBLIC_KEY_FILE> <NAME>
    ainarictl public_key list
    ainarictl public_key get <PUBLIC_KEY_UUID>
    ainarictl public_key delete <PUBLIC_KEY_UUID>
    ```

    example:

    ```bash
    ainarictl public_key upload -k ./ainari_key.pub my-key

    ┌─────────────┬────────────────────────────────────────────────────┐
    │ CREATED AT  │ 2026-09-26T20:03:31.680995885Z                     │
    │ CREATED BY  │ asdf                                               │
    │ FINGERPRINT │ SHA256:NDAzYbceDFgBNX08rg+jkvRqGZyPR+NZpDyIoLGtgRg │
    │ NAME        │ my-key                                             │
    │ UPDATED AT  │ 2026-09-26T20:03:31.680996125Z                     │
    │ UPDATED BY  │ asdf                                               │
    │ UUID        │ bd9f3a6b-df8f-42cc-803b-21f997feea96               │
    └─────────────┴────────────────────────────────────────────────────┘
    ```

=== "Python-SDK"

    The public key is given as string in its one-line openssh-representation.

    ```python
    from ainari_sdk import public_key

    with open("./ainari_key.pub") as f:
        result = public_key.upload_public_key(context, "my-key", f.read().strip())

    public_key.list_public_keys(context)    # {"public_keys": [{"uuid": ..., "name": ..., "fingerprint": ...}]}
    public_key.get_public_key(context, public_key_uuid)
    public_key.delete_public_key(context, public_key_uuid)
    public_key.delete_all_public_keys(context)
    ```

## VM types

A vm-type defines the number of cores, the amount of memory and the size of the local root-disk of
a virtual machine, which is created with it. The vm-types are shared by all projects, so every
user can list them and use them for new virtual machines.

!!! info

    Only admins are allowed to create, update and delete vm-types.

=== "CLI"

    ```bash
    ainarictl vm_type list
    ainarictl vm_type get <VM_TYPE_UUID>

    # admin only
    ainarictl vm_type create -c <NUMBER_OF_CORES> -m <AMOUNT_OF_MEMORY> -d <DISK_SIZE> <NAME>
    ainarictl vm_type update [-n <NAME>] [-c <NUMBER_OF_CORES>] [-m <AMOUNT_OF_MEMORY>] \
        [-d <DISK_SIZE>] <VM_TYPE_UUID>
    ainarictl vm_type delete <VM_TYPE_UUID>
    ```

    `vm_type update` only changes the values, which are given.

    example:

    ```bash
    ainarictl vm_type create -c 1 -m 1024 -d 5 small

    ┌──────────────────┬──────────────────────────────────────┐
    │ AMOUNT OF MEMORY │ 1024                                 │
    │ CREATED AT       │ 2026-10-03T16:20:11.512834114Z       │
    │ CREATED BY       │ asdf                                 │
    │ DISK SIZE        │ 5                                    │
    │ NAME             │ small                                │
    │ NUMBER OF CORES  │ 1                                    │
    │ UPDATED AT       │ 2026-10-03T16:20:11.512834325Z       │
    │ UPDATED BY       │ asdf                                 │
    │ UUID             │ 3c1f0d7e-5a2b-4e8f-9d61-7b4a2c9e1f05 │
    └──────────────────┴──────────────────────────────────────┘

    ainarictl vm_type list

    ┌──────────────────┬───────────┬────────┬─────────────────┬──────────────────────────────────────┐
    │ AMOUNT OF MEMORY │ DISK SIZE │  NAME  │ NUMBER OF CORES │                 UUID                 │
    ├──────────────────┼───────────┼────────┼─────────────────┼──────────────────────────────────────┤
    │ 1024             │ 5         │ small  │ 1               │ 3c1f0d7e-5a2b-4e8f-9d61-7b4a2c9e1f05 │
    │ 8192             │ 50        │ large  │ 8               │ a87e42b1-0c3d-4f59-8e16-d2b05f7c4a93 │
    └──────────────────┴───────────┴────────┴─────────────────┴──────────────────────────────────────┘
    ```

    Memory is given in MiB, the size of the local root-disk in GiB.

=== "Python-SDK"

    ```python
    from ainari_sdk import vm_type

    vm_type.list_vm_types(context)    # {"vm_types": [{"uuid": ..., "name": ..., "number_of_cores": ..., "amount_of_memory": ..., "disk_size": ...}]}
    vm_type.get_vm_type(context, vm_type_uuid)

    # admin only
    result = vm_type.create_vm_type(context,
                                    "small",
                                    1,       # number of cores
                                    1024,    # memory in MiB
                                    5)       # local root-disk in GiB

    # only the given values are changed
    vm_type.update_vm_type(context, vm_type_uuid, number_of_cores=4)
    vm_type.update_vm_type(context, vm_type_uuid, name="medium", amount_of_memory=4096,
                           disk_size=20)

    vm_type.delete_vm_type(context, vm_type_uuid)
    ```

## Virtual machines

A virtual machine is reserved on one of the sakura-hosts first. Afterwards the image and the public
key are installed into it and it is booted by a [task](#tasks) on this host. The host is addressed
over the `torii_address` of the virtual machine, which is the address of its [proxy](network.md#proxies).

The state of the virtual machine is shown in `vm_state`:

| State       | Description                                          |
| ----------- | ---------------------------------------------------- |
| `RESERVED`  | reserved on a host, but not created yet              |
| `CREATED`   | the task, which creates the virtual machine, is running |
| `RUNNING`   | booted                                               |
| `STOPPED`   | powered off                                          |
| `RESTORING` | the root-disk is reset to a snapshot                 |
| `MIGRATING` | the virtual machine is moved to another host         |
| `ERROR`     | something blocks the start of the virtual machine    |

### Create virtual machine

=== "CLI"

    `vm create` does both steps, the reservation and the creation. The number of cores, the
    memory and the size of the local root-disk are taken from the [vm-type](#vm-types).

    ```bash
    ainarictl vm create -t <VM_TYPE_UUID> \
        -u <NETWORK_UUID> -i <IMAGE_UUID> -k <PUBLIC_KEY_UUID> [--isolated_host] \
        [--host <HOST_UUID>] <NAME>
    ```

    With `--isolated_host` the virtual machine is only placed on a host, which is
    [isolated](administration.md#hosts) for the project.

    With `--host` an admin places the virtual machine on this specific [sakura-host](administration.md#hosts)
    instead of a randomly selected one. The creation fails, if the host has not enough free
    resources or its isolation doesn't match `--isolated_host`.

    example:

    ```bash
    ainarictl vm create -t 3c1f0d7e-5a2b-4e8f-9d61-7b4a2c9e1f05 \
        -u 1769874d-07e4-4bea-a11f-3ea09caa9ef4 \
        -i 0fefb138-6077-489a-930c-afad9c5c54bf \
        -k bd9f3a6b-df8f-42cc-803b-21f997feea96 \
        my-vm

    ┌─────────────────┬─────────────────────────────────────────────────────────────────────┐
    │ CREATED AT      │ 2026-09-26T20:03:37.596527148Z                                      │
    │ CREATED BY      │ asdf                                                                │
    │ DISK SIZE       │ 5                                                                   │
    │ DISK TYPE       │ LOCAL                                                               │
    │ IMAGE UUID      │ 0fefb138-6077-489a-930c-afad9c5c54bf                                │
    │ INTERNAL IP     │ 192.168.200.2                                                       │
    │ MEMORY SIZE     │ 1024                                                                │
    │ NAME            │ my-vm                                                               │
    │ NETWORK UUID    │ 1769874d-07e4-4bea-a11f-3ea09caa9ef4                                │
    │ NUMBER OF CORES │ 1                                                                   │
    │ TORII ADDRESS   │ https://943e56bb-c6e4-4716-a26c-f1fd46a45618.ainari.localhost:10042 │
    │ UPDATED AT      │ 2026-09-26T20:03:37.690766143Z                                      │
    │ UPDATED BY      │ asdf                                                                │
    │ UUID            │ 943e56bb-c6e4-4716-a26c-f1fd46a45618                                │
    │ VM STATE        │ CREATED                                                             │
    └─────────────────┴─────────────────────────────────────────────────────────────────────┘
    ```

    The creation runs in the background; repeat `ainarictl vm get <VIRTUAL_MACHINE_UUID>`, until
    `VM STATE` is `RUNNING`.

=== "Python-SDK"

    ```python
    from ainari_sdk import virtual_machine

    # 1. reserve the virtual machine on one of the sakura-hosts
    reserved = virtual_machine.reserve_virtual_machine(context,
                                                       "my-vm",
                                                       vm_type_uuid,
                                                       network_uuid,
                                                       isolated_host=False,
                                                       host_uuid=None)   # admin only

    # 2. install image and public key and boot it
    task = virtual_machine.create_virtual_machine(context,
                                                  reserved["torii_address"],
                                                  reserved["uuid"],
                                                  image_uuid,
                                                  public_key_uuid)

    # 3. wait until it is running
    while virtual_machine.get_virtual_machine(context, reserved["uuid"])["vm_state"] != "RUNNING":
        time.sleep(2.0)
    ```

    If the second step fails, the virtual machine stays reserved and has to be deleted. With
    `host_uuid` an admin places the virtual machine on this specific sakura-host, which fails with
    a `ConflictException`, if the host has not enough free resources.

### Get, list and delete virtual machines

=== "CLI"

    ```bash
    ainarictl vm list
    ainarictl vm get <VIRTUAL_MACHINE_UUID>
    ainarictl vm count
    ainarictl vm delete <VIRTUAL_MACHINE_UUID>
    ```

    example:

    ```bash
    ainarictl vm list

    ┌───────────┬─────────────┬───────┬─────────────────┬─────────────────────────────────────────────────────────────────────┬──────────────────────────────────────┐
    │ DISK SIZE │ MEMORY SIZE │  NAME │ NUMBER OF CORES │                            PROXY ADDRESS                            │                 UUID                 │
    ├───────────┼─────────────┼───────┼─────────────────┼─────────────────────────────────────────────────────────────────────┼──────────────────────────────────────┤
    │ 10        │ 2048        │ vm-1  │ 2               │ https://2310f0f6-f62f-439a-80c3-0f6ce9ba3bbd.ainari.localhost:10042 │ 2310f0f6-f62f-439a-80c3-0f6ce9ba3bbd │
    │ 5         │ 1024        │ my-vm │ 1               │ https://943e56bb-c6e4-4716-a26c-f1fd46a45618.ainari.localhost:10042 │ 943e56bb-c6e4-4716-a26c-f1fd46a45618 │
    └───────────┴─────────────┴───────┴─────────────────┴─────────────────────────────────────────────────────────────────────┴──────────────────────────────────────┘
    ```

    The deletion runs in the background:

    ```bash
    ainarictl vm delete 943e56bb-c6e4-4716-a26c-f1fd46a45618

    deletion of virtual machine '943e56bb-c6e4-4716-a26c-f1fd46a45618' started
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import virtual_machine

    virtual_machine.list_virtual_machines(context)    # {"virtual_machines": [...]}
    virtual_machine.get_virtual_machine_count(context)    # {"number_of_items": 2}
    virtual_machine.delete_virtual_machine(context, virtual_machine_uuid)
    virtual_machine.delete_all_virtual_machines(context)

    virtual_machine.get_virtual_machine(context, virtual_machine_uuid)

    # example-content of result:
    #
    # {
    #     "uuid": "943e56bb-c6e4-4716-a26c-f1fd46a45618",
    #     "name": "my-vm",
    #     "vm_state": "RUNNING",
    #     "number_of_cores": 1,
    #     "memory_size": 1024,
    #     "disk_type": "LOCAL",
    #     "disk_size": 5,
    #     "image_uuid": "0fefb138-6077-489a-930c-afad9c5c54bf",
    #     "network_uuid": "1769874d-07e4-4bea-a11f-3ea09caa9ef4",
    #     "internal_ip": "192.168.200.2",
    #     "torii_address": "https://943e56bb-c6e4-4716-a26c-f1fd46a45618.ainari.localhost:10042",
    #     "created_at": "2026-09-26T20:03:37.596527148Z",
    #     "created_by": "asdf",
    #     "updated_at": "2026-09-26T20:03:41.705820591Z",
    #     "updated_by": "asdf"
    # }
    ```

### Start, stop and reboot

Each of these creates a [task](#tasks) on the sakura-host of the virtual machine. A stopped
virtual machine keeps all of its resources.

=== "CLI"

    ```bash
    ainarictl vm stop <VIRTUAL_MACHINE_UUID>
    ainarictl vm start <VIRTUAL_MACHINE_UUID>
    ainarictl vm reboot <VIRTUAL_MACHINE_UUID>
    ```

    example:

    ```bash
    ainarictl vm stop 943e56bb-c6e4-4716-a26c-f1fd46a45618

    ┌─────────────┬─────────────────────────────────────────────────────────────────────┐
    │ CREATED BY  │ asdf                                                                │
    │ DESCRIPTION │ Stop virtual machine with UUID 943e56bb-c6e4-4716-a26c-f1fd46a45618 │
    │ FINISHED AT │ <nil>                                                               │
    │ MESSAGES    │ []                                                                  │
    │ QUEUED AT   │ 2026-09-26T20:03:43.047004500Z                                      │
    │ STARTED AT  │ <nil>                                                               │
    │ STATE       │ Queued                                                              │
    │ TASK TYPE   │ VirtualMachineStop                                                  │
    │ UUID        │ 0ae2b3ed-a008-4c31-a1a8-434f558d5be1                                │
    └─────────────┴─────────────────────────────────────────────────────────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import virtual_machine

    vm = virtual_machine.get_virtual_machine(context, virtual_machine_uuid)
    torii_address = vm["torii_address"]

    task = virtual_machine.stop_virtual_machine(context, torii_address, virtual_machine_uuid)
    task = virtual_machine.start_virtual_machine(context, torii_address, virtual_machine_uuid)
    task = virtual_machine.reboot_virtual_machine(context, torii_address, virtual_machine_uuid)
    ```

### Migrate virtual machine

!!! info

    Only admins are allowed to migrate virtual machines.

A virtual machine can be moved to another sakura-host, for example to empty a host for its
maintenance. It keeps its UUID, its internal IP, its `torii_address`, its floating IP and its
[network filters](network.md#network-filters).

- cold migration: the virtual machine is shut down gracefully, its local disk is transferred
  directly to the new host and it is booted there again, if it was running before. A
  [volume](storage.md#volumes) is not transferred, but opened by the new host.
- live migration: a running virtual machine with a volume is moved without stopping it. Its memory
  is sent over an encrypted channel between the hosts, it is only paused for the last part of the
  transfer. A short loss of packets is possible, until the network routes to the new host.
- a running virtual machine with a volume is migrated live by default, `--live=false` (`live` in
  the SDK) forces a cold migration. A virtual machine with a local disk can't be migrated live
  (`409`), a stopped one is always migrated cold.

The migration runs in the background. While the virtual machine is moved, its `vm_state` is
`MIGRATING` and it can not be started, stopped, rebooted, snapshotted or deleted and its network
filters can not be changed. The new host has to have enough free resources for the virtual machine
and the same kind of isolation as its current host. If the migration fails, the virtual machine is
started on its current host again.

=== "CLI"

    ```bash
    ainarictl vm migrate -t <TARGET_HOST_UUID> [--live[=false]] <VIRTUAL_MACHINE_UUID>
    ```

    example:

    ```bash
    ainarictl vm migrate -t 8f5be498-a942-4b6a-9542-f43e9a53c3e2 943e56bb-c6e4-4716-a26c-f1fd46a45618

    ┌──────────────────────┬──────────────────────────────────────┐
    │ SOURCE HOST UUID     │ edbb59ce-2714-4d97-9d4b-3ab532c961d3 │
    │ TARGET HOST UUID     │ 8f5be498-a942-4b6a-9542-f43e9a53c3e2 │
    │ VIRTUAL MACHINE UUID │ 943e56bb-c6e4-4716-a26c-f1fd46a45618 │
    └──────────────────────┴──────────────────────────────────────┘
    ```

    Repeat `ainarictl vm get <VIRTUAL_MACHINE_UUID>`, until `VM STATE` is not `MIGRATING`
    anymore. The used resources of the old host in `ainarictl host list` are released at the very
    end of the migration.

=== "Python-SDK"

    ```python
    from ainari_sdk import virtual_machine

    result = virtual_machine.migrate_virtual_machine(context,
                                                     virtual_machine_uuid,
                                                     target_host_uuid)
    # force a cold migration of a running virtual machine with a volume
    result = virtual_machine.migrate_virtual_machine(context,
                                                     virtual_machine_uuid,
                                                     target_host_uuid,
                                                     live=False)

    # example-content of result:
    #
    # {
    #     "virtual_machine_uuid": "943e56bb-c6e4-4716-a26c-f1fd46a45618",
    #     "source_host_uuid": "edbb59ce-2714-4d97-9d4b-3ab532c961d3",
    #     "target_host_uuid": "8f5be498-a942-4b6a-9542-f43e9a53c3e2"
    # }
    ```

    A second migration of the same virtual machine, while the first one runs, fails with a
    `ConflictException`, like a target host without enough free resources.

## Tasks

Actions, which take longer, run as tasks in the background on the sakura-host of a virtual machine:
the creation, start, stop and reboot of virtual machines and the snapshots. The steps of a
[migration](#migrate-virtual-machine) on the old and the new host are tasks as well
(`MigrationPrepare`, `MigrationImport`, `MigrationRemove` and `MigrationCancel`), which are started
by hanami. Saving the root-disk of a virtual machine into a [backup](backups.md) and restoring it
from a backup are the tasks `BackupSave` and `BackupRestore`, which are started by isekai. A
virtual machine, which is created again by a restore, gets a `VirtualMachineCreate`-task. The
`STATE` of a task
is one of `Created`, `Queued`, `Active`, `Finished`, `Aborted` or `Error`. In case of an error,
the reason is listed in `MESSAGES`.

=== "CLI"

    The CLI selects the sakura-host over the given virtual machine.

    ```bash
    ainarictl task list <VIRTUAL_MACHINE_UUID>
    ainarictl task get <VIRTUAL_MACHINE_UUID> <TASK_UUID>
    ainarictl task abort <VIRTUAL_MACHINE_UUID> <TASK_UUID>
    ```

    example:

    ```bash
    ainarictl task get 943e56bb-c6e4-4716-a26c-f1fd46a45618 0ae2b3ed-a008-4c31-a1a8-434f558d5be1

    ┌─────────────┬─────────────────────────────────────────────────────────────────────┐
    │ CREATED BY  │ asdf                                                                │
    │ DESCRIPTION │ Stop virtual machine with UUID 943e56bb-c6e4-4716-a26c-f1fd46a45618 │
    │ FINISHED AT │ 2026-09-26T20:03:43.083014431Z                                      │
    │ MESSAGES    │ []                                                                  │
    │ QUEUED AT   │ 2026-09-26T20:03:43.047004500Z                                      │
    │ STARTED AT  │ 2026-09-26T20:03:43.054219173Z                                      │
    │ STATE       │ Finished                                                            │
    │ TASK TYPE   │ VirtualMachineStop                                                  │
    │ UUID        │ 0ae2b3ed-a008-4c31-a1a8-434f558d5be1                                │
    └─────────────┴─────────────────────────────────────────────────────────────────────┘
    ```

=== "Python-SDK"

    The sakura-host is selected over the `torii_address` of a virtual machine on this host.

    ```python
    from ainari_sdk import task

    task.list_tasks(context, torii_address)    # {"tasks": [...]}
    task.get_task(context, torii_address, task_uuid)
    task.abort_task(context, torii_address, task_uuid)

    # wait until the task is done and check its result
    result = task.wait_for_task_finished(context, torii_address, task_uuid)
    if result["state"] != "Finished":
        print(result["messages"])
    ```

## Snapshots

A snapshot saves the root-disk of a virtual machine as new image with `is_snapshot` set. It can
be restored into a virtual machine later on. The root-disk is stored as qcow2-image, so the
`file_type` of a snapshot is `qcow2`. While the snapshot-task is still running, the image has the
`file_type` `unknown` and the `file_size` `0`. Its `image_status` is `ENCRYPTING`, while sakura copies
and encrypts the root-disk, then `UPLOADING`, while the encrypted file is stored, and `READY` at the
end. Only a `READY` snapshot can be restored.

!!! warning

    A running virtual machine is only paused during the copy, so data, which is still in its
    memory, is missing in the snapshot. Run `sync` inside the virtual machine right before creating
    the snapshot, or stop the virtual machine before.

!!! info

    Like an uploaded image, a snapshot is stored encrypted with a new generated secret. Alternatively
    an already existing [secret](storage.md#secrets) can be provided at the creation of the snapshot
    (`-s <SECRET_UUID>` in the CLI, `secret_uuid` in the SDK), which is used to encrypt the snapshot
    instead. Like a generated secret, it is deleted together with the snapshot.

The snapshot of a virtual machine, whose root-disk is a [volume](storage.md#volumes), is no image,
but a new volume with `is_snapshot` set:

- it has the size of the volume and counts to `max_volume` and `max_volume_size` of the quota
- it is `CREATING`, while the content of the volume is copied, and `AVAILABLE` at the end
- it can't be the root-disk of a virtual machine and can't be resized, but deleted like every
  other volume
- it is restored with `-v` in the CLI (`volume_uuid` in the API) and only into a virtual machine
  of the same project with a volume, which is at least as big as the snapshot. A snapshot-image is
  only restored into a virtual machine with a local disk and vice versa (`400` otherwise).
- the restore copies the snapshot within the onsen, while the virtual machine still runs, and
  switches the volume to the copy afterwards. The volume keeps its UUID and name. If the virtual
  machine can't be booted with the copy, it is booted with its old content again.

=== "CLI"

    ```bash
    ainarictl task create snapshot_create [-s <SECRET_UUID>] <VIRTUAL_MACHINE_UUID> <SNAPSHOT_NAME>
    ainarictl task create snapshot_restore -i <SNAPSHOT_IMAGE_UUID> <VIRTUAL_MACHINE_UUID>
    ainarictl task create snapshot_restore -v <SNAPSHOT_VOLUME_UUID> <VIRTUAL_MACHINE_UUID>
    ```

    example:

    ```bash
    ainarictl task create snapshot_create 943e56bb-c6e4-4716-a26c-f1fd46a45618 my-snapshot

    ┌─────────────┬──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
    │ CREATED BY  │ asdf                                                                                                                         │
    │ DESCRIPTION │ Create snapshot-image 0ff16ea5-5380-4f3d-af62-08b1fe5d615b of virtual machine with UUID 943e56bb-c6e4-4716-a26c-f1fd46a45618 │
    │ FINISHED AT │ <nil>                                                                                                                        │
    │ MESSAGES    │ []                                                                                                                           │
    │ QUEUED AT   │ 2026-09-26T20:06:03.073346092Z                                                                                               │
    │ STARTED AT  │ <nil>                                                                                                                        │
    │ STATE       │ Queued                                                                                                                       │
    │ TASK TYPE   │ SnapshotSave                                                                                                                 │
    │ UUID        │ ae64a8be-0031-4e72-8ba4-05939dbd2abe                                                                                         │
    └─────────────┴──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import task

    task.create_snapshot_save_task(context, torii_address, virtual_machine_uuid, "my-snapshot")
    # encrypt the snapshot with an already existing secret instead of a new generated one
    task.create_snapshot_save_task(context, torii_address, virtual_machine_uuid, "my-snapshot",
                                   secret_uuid=secret_uuid)
    task.create_snapshot_restore_task(context, torii_address, virtual_machine_uuid,
                                      snapshot_image_uuid)
    # virtual machine with a volume as root-disk
    task.create_snapshot_volume_restore_task(context, torii_address, virtual_machine_uuid,
                                             snapshot_volume_uuid)
    ```
