# Administration

Hosts, logs, projects, users and quotas. Most of these actions are only allowed for admins. The
login and the general behaviour of the CLI and the SDK are described in [CLI and
SDK](cli_sdk_docu.md).

## Hosts

The sakura-hosts run the virtual machines, the onsen-hosts store the images and snapshots. Both
register themselves at startup. An onsen-host, which is marked as backup-target, only stores the
[backups](backups.md) and never images or snapshots. It can only be marked, while it stores no
images or snapshots.

!!! info

    Only admins are allowed to manage hosts.

A sakura-host can be isolated, so it is only used by the virtual machines of a single project. An
isolated host is bound to the project of the first virtual machine, which is created with
`isolated_host` on it, and is released again, when its last virtual machine is deleted. Virtual
machines without `isolated_host` are never placed on isolated hosts and virtual machines with it
only on isolated hosts. The isolation can only be changed, while no virtual machine runs on the
host.

An admin can also place a new virtual machine on a specific host (see
[Create virtual machine](compute.md#create-virtual-machine)) and move an existing one to another
host (see [Migrate virtual machine](compute.md#migrate-virtual-machine)).

=== "CLI"

    ```bash
    ainarictl host list
    ainarictl host get <HOST_UUID>
    ainarictl host set_isolation <HOST_UUID> <true|false>
    ainarictl host delete <HOST_UUID>

    ainarictl onsen_host list
    ainarictl onsen_host get <HOST_UUID>
    ainarictl onsen_host set_backup_target <HOST_UUID> <true|false>
    ainarictl onsen_host delete <HOST_UUID>
    ```

    example:

    ```bash
    ainarictl host list

    ┌───────────────────────────┬───────────────────────┬────────────┬───────────────────────┬──────────────────┬─────────────┬──────────────┬─────────────────┬──────────────────────┬──────────────────────────────────────┐
    │ AMOUNT OF USED DISK SPACE │ AMOUNT OF USED MEMORY │ DISK SPACE │     HOST ADDRESS      │ IS HOST ISOLATED │ MEMORY SIZE │     NAME     │ NUMBER OF CORES │ USED NUMBER OF CORES │                 UUID                 │
    ├───────────────────────────┼───────────────────────┼────────────┼───────────────────────┼──────────────────┼─────────────┼──────────────┼─────────────────┼──────────────────────┼──────────────────────────────────────┤
    │ 10                        │ 2048                  │ 211        │ http://sakura-2:11420 │ true             │ 64209       │ c248af01c8a1 │ 16              │ 2                    │ 5251f5ab-587b-41a6-a12c-f847d6931e68 │
    │ 10                        │ 2048                  │ 211        │ http://sakura:11420   │ false            │ 64209       │ 25310b148a34 │ 16              │ 2                    │ f882fe4e-bab3-4ac7-b464-687ea3ef3571 │
    └───────────────────────────┴───────────────────────┴────────────┴───────────────────────┴──────────────────┴─────────────┴──────────────┴─────────────────┴──────────────────────┴──────────────────────────────────────┘
    ```

    Memory is given in MiB, disk-space in GiB.

    ```bash
    ainarictl onsen_host list

    ┌──────────────┬───────────────────────────┬──────────────────┬──────────────┬──────────────────┬──────────────────────────────────────┐
    │ BACKEND TYPE │       HOST ADDRESS        │ IS BACKUP TARGET │     NAME     │ SUPPORTS VOLUMES │                 UUID                 │
    ├──────────────┼───────────────────────────┼──────────────────┼──────────────┼──────────────────┼──────────────────────────────────────┤
    │ LOCAL        │ http://onsen:10426        │ false            │ 030d86097138 │ true             │ d71a767d-3875-4807-a8fc-36d369e166b1 │
    │ LOCAL        │ http://onsen-backup:10426 │ true             │ 470dc9c5a52a │ false            │ f05c3e99-541d-45af-aa41-1ab648bb642c │
    └──────────────┴───────────────────────────┴──────────────────┴──────────────┴──────────────────┴──────────────────────────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import host

    host.list_hosts(context)
    host.get_host(context, host_uuid)
    host.set_host_isolation(context, host_uuid, True)
    host.delete_host(context, host_uuid)

    host.list_onsen_hosts(context)
    host.get_onsen_host(context, host_uuid)
    host.set_onsen_host_backup_target(context, host_uuid, True)
    host.delete_onsen_host(context, host_uuid)

    # example-content of the result of list_hosts:
    #
    # {
    #     "hosts": [
    #         {
    #             "uuid": "5251f5ab-587b-41a6-a12c-f847d6931e68",
    #             "name": "c248af01c8a1",
    #             "host_address": "http://sakura-2:11420",
    #             "number_of_cores": 16,
    #             "used_number_of_cores": 2,
    #             "memory_size": 64209,
    #             "amount_of_used_memory": 2048,
    #             "disk_space": 211,
    #             "amount_of_used_disk_space": 10,
    #             "is_host_isolated": true
    #         },
    #         ...
    #     ]
    # }
    ```

## Error and audit log

Omikuji collects the internal errors and the api-requests of all components centrally. The
error-log contains every internal error together with the component and the host, where it
occurred, and the user and project, whose request caused it. The audit-log contains every request
against the api of a component with its type and endpoint. The entries are only added by the
components themselves, so they can only be read, but not changed or deleted.

!!! info

    Only admins are allowed to read the error- and audit-log.

Both lists are sorted by the creation-time of the entries with the newest first. They can be
filtered by project, user and host and limited to a maximum number of entries, which is 100, if it
is not set.

=== "CLI"

    ```bash
    ainarictl error_log list [--project <PROJECT_ID>] [--user <USER_ID>] [--host <HOST_NAME>] [--limit <NUMBER>]
    ainarictl error_log get <ENTRY_UUID>

    ainarictl audit_log list [--project <PROJECT_ID>] [--user <USER_ID>] [--host <HOST_NAME>] [--limit <NUMBER>]
    ainarictl audit_log get <ENTRY_UUID>
    ```

    example:

    ```bash
    ainarictl audit_log list --user asdf --limit 2

    ┌────────────────┬────────────────────────────────┬──────────────────────────┬──────────────┬──────────────┬──────────────┬─────────┬──────────────────────────────────────┐
    │ COMPONENT NAME │           CREATED AT           │         ENDPOINT         │  HOST NAME   │  PROJECT ID  │ REQUEST TYPE │ USER ID │                 UUID                 │
    ├────────────────┼────────────────────────────────┼──────────────────────────┼──────────────┼──────────────┼──────────────┼─────────┼──────────────────────────────────────┤
    │ miko           │ 2026-10-10T20:15:31.506364899Z │ /v1alpha/endpoints       │ 98f844d338bf │ default-asdf │ GET          │ asdf    │ 265d9234-0297-430f-b87d-3465ae57a29a │
    │ omikuji        │ 2026-10-10T20:14:56.038895072Z │ /v1alpha/audit_log/admin │ 510a6b6407fb │ default-asdf │ GET          │ asdf    │ 171bb3b8-b7a4-4a1c-804b-1bb616d95148 │
    └────────────────┴────────────────────────────────┴──────────────────────────┴──────────────┴──────────────┴──────────────┴─────────┴──────────────────────────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import audit_log, error_log

    # every filter is optional
    error_log.list_error_logs(context, project_id=None, user_id=None, host_name=None, limit=None)
    error_log.get_error_log(context, entry_uuid)

    audit_log.list_audit_logs(context, project_id=None, user_id=None, host_name=None, limit=None)
    audit_log.get_audit_log(context, entry_uuid)

    # example-content of the result of list_error_logs:
    #
    # {
    #     "entries": [
    #         {
    #             "uuid": "1df55583-ef83-43c1-a10c-71df71b3ccc4",
    #             "message": "Task b95d8f26-0520-410b-bfe5-85af4e17b25f (Create virtual machine with UUID cf7b3ad5-d3a9-4868-9f9c-cd148ef14ac5) failed: cloud-localds failed with exit status: exit status: 1",
    #             "component_name": "sakura",
    #             "host_name": "06e69bf521b8",
    #             "user_id": "asdf",
    #             "project_id": "default-asdf",
    #             "created_at": "2026-10-10T20:14:16.408813599Z"
    #         },
    #         ...
    #     ]
    # }
    #
    # the entries of the audit-log have the fields "request_type" and "endpoint" instead of
    # "message"
    ```

    The entries of background jobs, which no user caused, have an empty `user_id` and
    `project_id`. Without omikuji in the deployment, `context.omikuji_address` is empty.

## Projects

Projects are used for logical separation of the resources of users.

!!! info

    Only admins are allowed to manage projects and their users. Listing the users of the project
    of the current login is allowed for every user of this project.

!!! info "Deleting a project"

    Only projects without any resources can be deleted. Before a project is deleted, it is checked,
    if there are still virtual machines, networks, floating IPs, images, secrets or public-keys
    within the project. If there is at least one of them, the delete is rejected with a conflict
    and the remaining resources are listed in the error-message. They have to be deleted first.

    Additionally, no user with the role `admin` or `member` may be assigned to the project anymore,
    because these users could create a new resource at the same time as the delete. They have to
    be removed from the project with `remove_user_from_project` or made observers with
    `set_project_role` first, otherwise the delete is rejected with a conflict, which names them.
    Observers can't create resources, so they don't block the delete.

    Together with the project, its quota and the assignments of all of its users are deleted.

    The default-project `default-<USER_ID>` of a user can never be deleted directly, it is only
    deleted together with its user. So every user always has its default-project. Within its own
    default-project, a user can also not be removed with `remove_user_from_project` or made an
    observer with `set_project_role`.

=== "CLI"

    ```bash
    ainarictl project create -n <NAME> <PROJECT_ID>
    ainarictl project list
    ainarictl project get <PROJECT_ID>
    ainarictl project delete <PROJECT_ID>
    ainarictl project add_user_to_project <PROJECT_ID> <USER_ID> <PROJECT_ROLE>
    ainarictl project remove_user_from_project <PROJECT_ID> <USER_ID>
    ainarictl project list_users_in_project_admin <PROJECT_ID>

    # every user, not only admins: users of the project of the current login and the role of
    # each of them
    ainarictl project list_users_in_project
    ```

    `<PROJECT_ROLE>` is one of `admin`, `member` or `observer`. A user can be added to the same
    project only once at the same time.

    example:

    ```bash
    ainarictl project create -n "my project" my_project

    ┌────────────┬─────────────────────────────────────┐
    │ CREATED AT │ 2026-09-26T20:03:31.501358043+00:00 │
    │ CREATED BY │ asdf                                │
    │ ID         │ my_project                          │
    │ NAME       │ my project                          │
    │ UPDATED AT │ 2026-09-26T20:03:31.501360318+00:00 │
    │ UPDATED BY │ asdf                                │
    └────────────┴─────────────────────────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import project

    result = project.create_project(context, "my_project", "my project")

    project.list_projects(context)
    # {"projects": [{"id": "my_project", "name": "my project", "lock": None}]}
    project.get_project(context, "my_project")
    project.delete_project(context, "my_project")
    project.delete_all_projects(context)

    project.add_user_to_project(context, "my_project", "my_user", "member")
    # {"user_id": "my_user", "project_id": "my_project", "project_role": "member"}
    project.list_users_in_project_admin(context, "my_project")
    # {"members": [{"user_id": "my_user", "project_role": "member"}, ...]}
    project.remove_user_from_project(context, "my_project", "my_user")

    # every user, not only admins: users of the project of the context and the role of each of
    # them
    project.list_users_in_project(context)
    # {"members": [{"user_id": "my_user", "project_role": "member"}, ...]}
    ```

### Lock of a project

The resources of a locked project can only be read, every change is rejected with `423`. A project
is locked by its [backups](backups.md) and restores for the time of their job. An admin can also
lock a project, for example for a maintenance, with a reason, which is shown with the lock.

A failed restore keeps its project locked, so nobody works on a half restored project. The lock is
removed by repeating the restore with `--force` or by an admin with `project unlock`, which removes
every lock, also the one of a job. The lock of an admin is never taken over by a backup or a
restore, they are rejected with `409`. A locked project can't be deleted.

!!! info

    Only admins are allowed to lock and unlock projects. The lock is shown in the field `lock` of
    `project get` and `project list`, where the CLI only prints its reason, and `token validate`
    returns `project_locked`, if the project of the token is locked.

=== "CLI"

    ```bash
    ainarictl project lock <PROJECT_ID> <REASON>
    ainarictl project unlock <PROJECT_ID>
    ```

    example:

    ```bash
    ainarictl project lock default-asdf "maintenance of the network"

    ┌────────────┬──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
    │ LOCK       │ {"lock_reason":"maintenance of the network","locked_at":"2026-10-25T20:38:56.154233692Z","locked_by_job":"00000000-0000-0000-0000-000000000000"} │
    │ PROJECT ID │ default-asdf                                                                                                                                     │
    └────────────┴──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
    ```

    The lock of an admin has the nil-UUID as `locked_by_job`, the lock of a backup or a restore the
    UUID of its job.

=== "Python-SDK"

    ```python
    from ainari_sdk import project

    project.lock_project(context, "my_project", "maintenance of the network")
    project.get_project(context, "my_project")["lock"]
    # {"locked_by_job": "00000000-0000-0000-0000-000000000000",
    #  "lock_reason": "maintenance of the network", "locked_at": "2026-10-25T20:37:48.640601206Z"}
    project.unlock_project(context, "my_project")
    ```

## Users

!!! info

    Only admins are allowed to manage users.

!!! info "Deleting a user"

    A user can not delete himself, this is rejected with a conflict.

    A user can only be deleted, if its default-project `default-<USER_ID>` contains no resources
    (virtual machines, networks, floating IPs, images, secrets or public-keys) anymore. Otherwise
    the delete is rejected with a conflict and the remaining resources are named in the
    error-message. The resources of other projects are not checked.

    To prevent, that a new resource is created in the default-project during the delete, all users
    with the role `admin` or `member` in the default-project are made observers first, which
    invalidates their tokens. After a short wait for requests, which were still running, the
    default-project is checked again. If it contains resources now, the old roles are restored and
    the delete is rejected as well.

    Then the user is deleted together with its default-project, including its quota and the
    assignments of all of its users. The user is removed from all other projects, but these
    projects are never deleted, also if the user was the only user there.

!!! info "Changing the passphrase"

    Every user can change its own passphrase by providing the old and the new passphrase. An admin
    can set a new passphrase for any user without the old passphrase. The new passphrase is used
    for all future logins, already existing tokens stay valid.

=== "CLI"

    ```bash
    ainarictl user create -n <NAME> [--is_admin] <USER_ID>
    ainarictl user list
    ainarictl user get <USER_ID>
    ainarictl user delete <USER_ID>
    ainarictl user set_project_role <USER_ID> <PROJECT_ID> <PROJECT_ROLE>

    ainarictl user change_passphrase_admin <USER_ID>

    # every user, not only admins: own projects and the role in each of them
    ainarictl user list_user_projects

    # every user, not only admins: change the own passphrase
    ainarictl user change_passphrase
    ```

    `<PROJECT_ROLE>` is one of `admin`, `member` or `observer`. `set_project_role` only changes the
    role of a user, who was already added to the project.

    Without `-p <PASSPHRASE>` the passphrase is requested interactively, where a new passphrase has
    to be entered two times. For `change_passphrase` the old passphrase is requested as well, if
    not given by `--old_passphrase <OLD_PASSPHRASE>`. These flags should only be used for automated
    testing, because the passphrase is visible in the command-line and the shell-history.

    example:

    ```bash
    ainarictl user create -n "my user" my_user

    ┌────────────┬─────────────────────────────────────┐
    │ CREATED AT │ 2026-09-26T20:03:31.521602790+00:00 │
    │ CREATED BY │ asdf                                │
    │ ID         │ my_user                             │
    │ IS ADMIN   │ false                               │
    │ NAME       │ my user                             │
    │ UPDATED AT │ 2026-09-26T20:03:31.521603672+00:00 │
    │ UPDATED BY │ asdf                                │
    └────────────┴─────────────────────────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import user

    result = user.create_user(context, "my_user", "my user", "my-passphrase", False)

    user.list_users(context)    # {"users": [{"id": ..., "name": ..., "is_admin": "false"}]}
    user.get_user(context, "my_user")
    user.delete_user(context, "my_user")
    user.delete_all_user(context)

    user.set_project_role(context, "my_user", "my_project", "observer")
    user.change_passphrase_admin(context, "my_user", "new-passphrase")

    # every user, not only admins: own projects and the role in each of them
    user.list_user_projects(context)
    # {"projects": [{"project_id": "default-my_user", "project_role": "admin"}, ...]}

    # every user, not only admins: change the own passphrase
    user.change_passphrase(context, "old-passphrase", "new-passphrase")
    ```

## Quotas

Maximum number of resources per project. The resources of all users of a project count against the
same quota. Every project gets a quota with a limit of 10 for each resource, when it is created,
and a limit of 100 GiB for the size of all its volumes together (`max_volume_size`).
Every user can see the quota of the project of the current login, only admins can see and set the
quotas of other projects.

=== "CLI"

    ```bash
    # quota of the project of the current login
    ainarictl quota show

    # admin only
    ainarictl quota list
    ainarictl quota get <PROJECT_ID>
    ainarictl quota set <PROJECT_ID> \
        --max_virtual_machine <N> --max_image <N> --max_secret <N> \
        --max_network <N> --max_floating_ip <N> \
        --max_volume <N> --max_volume_size <GIB>
    ```

    example:

    ```bash
    ainarictl quota list

    ┌─────────────────┬───────────┬─────────────┬────────────┬─────────────────────┬──────────────┐
    │ MAX FLOATING IP │ MAX IMAGE │ MAX NETWORK │ MAX SECRET │ MAX VIRTUAL MACHINE │ PROJECT ID   │
    ├─────────────────┼───────────┼─────────────┼────────────┼─────────────────────┼──────────────┤
    │ 10              │ 10        │ 10          │ 10         │ 10                  │ default-asdf │
    │ 2               │ 5         │ 2           │ 5          │ 5                   │ my_project   │
    └─────────────────┴───────────┴─────────────┴────────────┴─────────────────────┴──────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import quota

    quota.get_own_quota(context)

    # admin only
    quota.list_quotas(context)    # {"quotas": [...]}
    quota.get_quota(context, "my_project")
    quota.set_quota(context, "my_project",
                    5,    # max_virtual_machine
                    5,    # max_image
                    5,    # max_secret
                    2,    # max_network
                    2,    # max_floating_ip
                    max_volume=5,
                    max_volume_size=200)
    ```
