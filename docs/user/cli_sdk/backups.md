# Backups

Isekai saves single virtual machines or whole projects as backups and restores them again, also
into another project or another deployment. Isekai is optional, so a deployment without it
returns no address for it.

| Kind            | Content                                                                                                                                          |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| project         | the project with its quota, secrets, public keys, images and snapshots, networks, virtual machines, network filters, floating IPs and a copy of the root-disk of every virtual machine |
| virtual machine | the virtual machine with a copy of its root-disk, its public key, its network and its network filters                                              |

Users and their assignments to the project are never part of a backup, they are managed by an
admin over the [projects](administration.md#projects) and [users](administration.md#users).

A backup and a restore run as job in the background, which can be followed over its UUID. During
the job the project is locked, so its resources can only be read and every change is rejected with
`423`. A second backup or restore of the same project is rejected with `409` meanwhile (see
[Lock of a project](administration.md#lock-of-a-project)).

!!! warning "Passphrase"

    A backup is encrypted with a key, which is derived from its passphrase, which has to have at
    least 12 characters. The passphrase is never stored, so a backup can't be restored without it.

    The CLI never takes the passphrase as argument, because it would be visible in the history of
    the shell. It is read from the file of `--passphrase_file`, from the env-variable
    `AINARI_BACKUP_PASSPHRASE` or from the terminal, where a new passphrase is requested two times.

!!! info "Permissions"

    Admins and members of a project can create and list its backups, observers can only list
    them. Only admins of the project can restore and delete them. A restore into another project
    and the import of foreign backups is only allowed for admins.

## Create a backup

The root-disks of the virtual machines are saved by their sakura-hosts. A running virtual machine
is only paused, while its root-disk is copied, so data, which is still in its memory, is missing in
the backup. With `--stop_vms` (`--stop_vm` for a single virtual machine) the running virtual
machines are shut down for the time of their copy and started again afterwards.

The images and snapshots of the project are copied into the backup as well, so it is
self-contained. `--without_images` only saves their metadata, which makes the backup smaller and
faster, but they can't be restored then.

=== "CLI"

    ```bash
    ainarictl backup create_project [--stop_vms] [--without_images] [-w] <BACKUP_NAME>
    ainarictl backup create_vm [--stop_vm] [-w] <VIRTUAL_MACHINE_UUID> <BACKUP_NAME>
    ```

    Without `-w` the command returns, as soon as the job is queued. `-w` waits, until the job is
    finished, prints its steps meanwhile and exits with `1`, if the job failed.

    example:

    ```bash
    export AINARI_BACKUP_PASSPHRASE=my-backup-passphrase
    ainarictl backup create_vm -w 33fb6332-7528-46a0-b4c2-aad32bf0b7dd cli-vm-backup

    ┌──────────────────────┬──────────────────────────────────────┐
    │ AINARI VERSION       │ 0.22.0                               │
    │ CREATED AT           │ 2026-10-25T20:02:43.183998495Z       │
    │ CREATED BY           │ asdf                                 │
    │ FILE COUNT           │ 5                                    │
    │ HOST UUID            │ f05c3e99-541d-45af-aa41-1ab648bb642c │
    │ KIND                 │ VIRTUAL_MACHINE                      │
    │ NAME                 │ cli-vm-backup                        │
    │ PROJECT ID           │ default-asdf                         │
    │ STATE                │ READY                                │
    │ TOTAL SIZE           │ 1917586598                           │
    │ UUID                 │ 87b415d3-5c04-4e9b-bb72-ccdf619765ab │
    │ VIRTUAL MACHINE UUID │ 33fb6332-7528-46a0-b4c2-aad32bf0b7dd │
    └──────────────────────┴──────────────────────────────────────┘
    job:
    ┌─────────────┬──────────────────────────────────────┐
    │ BACKUP UUID │ 87b415d3-5c04-4e9b-bb72-ccdf619765ab │
    │ CREATED AT  │ 2026-10-25T20:02:43.212337005Z       │
    │ CREATED BY  │ asdf                                 │
    │ FINISHED AT │ 2026-10-25T20:02:52.800160078Z       │
    │ JOB TYPE    │ BACKUP                               │
    │ MESSAGES    │                                      │
    │ PROJECT ID  │ default-asdf                         │
    │ STARTED AT  │ 2026-10-25T20:02:43.263190932Z       │
    │ STATE       │ FINISHED                             │
    │ STEP        │ finished                             │
    │ UUID        │ 01c35b71-94a8-473b-b467-af084f7de348 │
    └─────────────┴──────────────────────────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import backup

    result = backup.create_project_backup(context, "my-backup", passphrase,
                                          stop_vms=False, include_images=True)
    result = backup.create_virtual_machine_backup(context, virtual_machine_uuid, "my-vm-backup",
                                                  passphrase, stop_vm=False)
    # {"backup": {"uuid": "...", "state": "CREATING", ...}, "job": {"uuid": "...", ...}}

    job = backup.wait_for_job_finished(context, result["job"]["uuid"])
    # job["state"] is "FINISHED" or "ERROR", job["messages"] contains the reason of a failure
    ```

## Get, list and delete backups

The `state` of a backup is `CREATING`, while its job runs, and `READY`, when it can be restored.
A failed backup gets the state `ERROR`, its files are removed again and it can only be deleted.
The number and size of the files of a backup are only known, after it was finished.

Deleting a backup removes all its files. A backup, which is created or restored right now, can't
be deleted (`409`).

=== "CLI"

    ```bash
    ainarictl backup list [--project <PROJECT_ID>]
    ainarictl backup get <BACKUP_UUID>
    ainarictl backup delete <BACKUP_UUID>
    ```

    Admins see the backups of all projects, which can be restricted to one project with
    `--project`.

    example:

    ```bash
    ainarictl backup list

    ┌────────────────┬────────────────────────────────┬────────────┬────────────┬──────────────────────────────────────┬─────────────────┬───────────────────────────┬──────────────┬───────┬────────────┬──────────────────────────────────────┬──────────────────────────────────────┐
    │ AINARI VERSION │           CREATED AT           │ CREATED BY │ FILE COUNT │              HOST UUID               │      KIND       │           NAME            │  PROJECT ID  │ STATE │ TOTAL SIZE │                 UUID                 │         VIRTUAL MACHINE UUID         │
    ├────────────────┼────────────────────────────────┼────────────┼────────────┼──────────────────────────────────────┼─────────────────┼───────────────────────────┼──────────────┼───────┼────────────┼──────────────────────────────────────┼──────────────────────────────────────┤
    │ 0.22.0         │ 2026-10-25T20:02:43.183998495Z │ asdf       │ 5          │ f05c3e99-541d-45af-aa41-1ab648bb642c │ VIRTUAL_MACHINE │ cli-vm-backup             │ default-asdf │ READY │ 1917586598 │ 87b415d3-5c04-4e9b-bb72-ccdf619765ab │ 33fb6332-7528-46a0-b4c2-aad32bf0b7dd │
    │ 0.22.0         │ 2026-10-25T20:00:11.844816329Z │ asdf       │ 9          │ f05c3e99-541d-45af-aa41-1ab648bb642c │ PROJECT         │ local-stack-test-5775b092 │ default-asdf │ READY │ 4390200248 │ 2cd90788-9e10-40fc-9bcb-db3bbde092ac │ <nil>                                │
    └────────────────┴────────────────────────────────┴────────────┴────────────┴──────────────────────────────────────┴─────────────────┴───────────────────────────┴──────────────┴───────┴────────────┴──────────────────────────────────────┴──────────────────────────────────────┘
    ```

    The total size is given in bytes.

=== "Python-SDK"

    ```python
    from ainari_sdk import backup

    backup.list_backups(context)                  # {"backups": [{"uuid": "...", ...}, ...]}
    backup.list_backups(context, project_id="my_project")
    backup.get_backup(context, backup_uuid)
    backup.delete_backup(context, backup_uuid)
    ```

## Restore a backup

A backup of a project is restored into its own project or with `--target_project` into another
one, which is created, if it doesn't exist. A backup of a virtual machine is restored into the
project of the login or into `--target_project`, which must exist then.

A restore always calculates its plan first: which resources get a new UUID, which are overwritten,
which are deleted and how the quota of the project is used afterwards. A wrong passphrase or a
manipulated backup is rejected with `400`, before anything is changed. With `--dry_run` only the
plan is shown and nothing is changed.

| Option                   | Effect                                                                                                                                    |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------- |
| (none)                   | a resource keeps its UUID, if it is free, otherwise it gets a new one. In another project all resources get new UUIDs.                     |
| `--force`                | existing resources with the same UUID are overwritten, a virtual machine gets the root-disk of the backup                                 |
| `--prune`                | only together with `--force` and for a backup of a project: the resources of the project, which are not part of the backup, are deleted    |
| `--start_vms`            | all restored virtual machines are started, otherwise they get the power-state, which they had at the time of the backup                    |
| `--without_dependencies` | a backup of a virtual machine doesn't create its network from the backup, if the network is missing in the project                        |
| `--dry_run`              | only shows the plan                                                                                                                       |

Floating IPs are always allocated again out of the pool of the deployment, so they can get other
addresses. A restore, which would exceed the quota of the project, is rejected with `409`.

!!! warning "Failed restore"

    If a restore fails, after it has changed the project, the project stays locked, so nobody works
    on a half restored project. The restore can be repeated with `--force`, which takes over the
    lock of the failed restore, or an admin removes the lock with `ainarictl project unlock`.

=== "CLI"

    ```bash
    ainarictl backup restore [--force] [--prune] [--target_project <PROJECT_ID>] [--start_vms] \
        [--without_dependencies] [--dry_run] [-w] <BACKUP_UUID>
    ```

    The plan is printed as tables, followed by the job. `-w` waits for the job like at the creation
    of a backup.

    example:

    ```bash
    ainarictl backup restore --force --dry_run 87b415d3-5c04-4e9b-bb72-ccdf619765ab

    Enter passphrase of the backup:
    target project: default-asdf
    overwritten resources:
    ┌─────────────────────────────┬─────────────────┬──────────────────────────────────────┐
    │            NAME             │  RESOURCE TYPE  │                 UUID                 │
    ├─────────────────────────────┼─────────────────┼──────────────────────────────────────┤
    │ local-stack-test-5775b092-1 │ virtual_machine │ 33fb6332-7528-46a0-b4c2-aad32bf0b7dd │
    └─────────────────────────────┴─────────────────┴──────────────────────────────────────┘
    quota after the restore:
    ┌───────────────┬─────────┬─────┬─────────────────┐
    │ AFTER RESTORE │ CURRENT │ MAX │  RESOURCE TYPE  │
    ├───────────────┼─────────┼─────┼─────────────────┤
    │ 2             │ 2       │ 10  │ virtual_machine │
    │ 2             │ 2       │ 10  │ floating_ip     │
    │ 1             │ 1       │ 10  │ network         │
    └───────────────┴─────────┴─────┴─────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import backup

    # only the plan
    result = backup.restore_backup(context, backup_uuid, passphrase, force=True, dry_run=True)
    plan = result["plan"]
    # {"target_project_id": "...", "create_project": False, "id_map": [...], "overwritten": [...],
    #  "deleted": [...], "quota": [...], "warnings": [...]}

    result = backup.restore_backup(context, backup_uuid, passphrase,
                                   force=False,
                                   prune=False,
                                   target_project_id=None,
                                   start_vms=False,
                                   include_dependencies=True)
    job = backup.wait_for_job_finished(context, result["job"]["uuid"])
    # job["id_map"]: [{"resource_type": "virtual_machine", "old_uuid": "...", "new_uuid": "..."}]
    ```

## Jobs

Every backup and restore is a job. The `step` of a job shows, what it does right now, or the step,
where it failed. A finished restore lists the resources, which got a new UUID, in its `id_map`.

=== "CLI"

    ```bash
    ainarictl backup job_list [--backup <BACKUP_UUID>]
    ainarictl backup job_get <JOB_UUID>
    ```

    `job_list` doesn't show the messages and the id-map of the jobs, `job_get` shows them.

    example:

    ```bash
    ainarictl backup job_list --backup 87b415d3-5c04-4e9b-bb72-ccdf619765ab

    ┌──────────────────────────────────────┬────────────────────────────────┬────────────┬────────────────────────────────┬──────────┬──────────────┬────────────────────────────────┬──────────┬──────────┬──────────────────────────────────────┐
    │             BACKUP UUID              │           CREATED AT           │ CREATED BY │          FINISHED AT           │ JOB TYPE │  PROJECT ID  │           STARTED AT           │  STATE   │   STEP   │                 UUID                 │
    ├──────────────────────────────────────┼────────────────────────────────┼────────────┼────────────────────────────────┼──────────┼──────────────┼────────────────────────────────┼──────────┼──────────┼──────────────────────────────────────┤
    │ 87b415d3-5c04-4e9b-bb72-ccdf619765ab │ 2026-10-25T20:03:07.516652431Z │ asdf       │ 2026-10-25T20:03:23.894842388Z │ RESTORE  │ default-asdf │ 2026-10-25T20:03:07.569398191Z │ FINISHED │ finished │ 31470db3-1710-457d-bd65-d6170309e1c3 │
    │ 87b415d3-5c04-4e9b-bb72-ccdf619765ab │ 2026-10-25T20:02:43.212337005Z │ asdf       │ 2026-10-25T20:02:52.800160078Z │ BACKUP   │ default-asdf │ 2026-10-25T20:02:43.263190932Z │ FINISHED │ finished │ 01c35b71-94a8-473b-b467-af084f7de348 │
    └──────────────────────────────────────┴────────────────────────────────┴────────────┴────────────────────────────────┴──────────┴──────────────┴────────────────────────────────┴──────────┴──────────┴──────────────────────────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import backup

    backup.list_jobs(context)                     # {"jobs": [{"uuid": "...", ...}, ...]}
    backup.list_jobs(context, backup_uuid=backup_uuid)
    backup.get_job(context, job_uuid)
    ```

## Import of foreign backups

The backups are stored on onsen-hosts, which are marked as backup-target (see [Hosts](administration.md#hosts)).
A backup is one directory, which can be copied into the directory `backups/` of a backup-target
of another deployment, for example for a disaster-recovery. `backup scan` lists these backups,
which are not known yet, and `backup import` registers one of them, after its passphrase was
checked. Afterwards it can be restored like every other backup, also into a new project. The users
of the old deployment are not part of the backup and have to be created and assigned again.

!!! info

    Only admins are allowed to scan and import backups.

=== "CLI"

    ```bash
    ainarictl backup scan <ONSEN_HOST_UUID>
    ainarictl backup import [-n <NAME>] <ONSEN_HOST_UUID> <BACKUP_UUID>
    ```

    A backup without manifest is incomplete (`HAS MANIFEST` is `false`) and can't be imported.
    Without `-n`, the imported backup is named `imported-<BACKUP_UUID>`.

=== "Python-SDK"

    ```python
    from ainari_sdk import backup

    backup.scan_backup_target(context, onsen_host_uuid)
    # {"backups": [{"uuid": "...", "has_manifest": true}, ...]}
    backup.import_backup(context, onsen_host_uuid, backup_uuid, passphrase, name="old-backup")
    ```
