# General information

The CLI `ainarictl` and the Python-SDK provide functions to interact with the API of Ainari. The
CLI is based on the Go-SDK in `src/sdk/go/ainari_sdk`. This page describes the installation, the
login and the general behaviour; the resources are described on their own pages:

- [Compute](compute.md): public keys, vm-types, virtual machines, tasks and snapshots
- [Storage](storage.md): images, volumes and secrets
- [Network](network.md): networks, floating IPs, network filters and proxies
- [Backups](backups.md): backup and restore of virtual machines and projects
- [Administration](administration.md): hosts, error- and audit-log, projects, users and quotas

For a complete walk-through from the upload of an image to the ssh-login into a virtual machine,
see the [Example-Workflow](example_workflow.md).

## Installation

=== "CLI"

    Requires `go` in the version of `src/cli/ainarictl/go.mod`.

    ```bash
    git clone https://github.com/kitsudaiki/ainari.git
    cd ainari/src/cli/ainarictl/

    go build .
    ```

    Alternatively the pre-build binary can be downloaded from the
    [file-share](https://files.ainari.cloud/).

=== "Python-SDK"

    ```bash
    git clone https://github.com/kitsudaiki/ainari.git

    # create python-env (optional)
    python3 -m venv ainari_sdk_env
    source ainari_sdk_env/bin/activate

    pip3 install ./ainari/src/sdk/python/ainari_sdk
    ```

## Login

Every action requires a token of the user, which is requested from miko. The login starts a
session, which returns a short-living access-token and a refresh-token. Besides the tokens, miko
returns the addresses of all other components, so only the address of miko is required.

- The SDKs refresh the access-token automatically, 30 seconds before it expires and once after a
  request was rejected with `401`.
- A session can only be refreshed until its maximal lifetime (6 hours by default), then a new
  login is required.

=== "CLI"

    The address and the login-credentials are set via environment-variables. Every command logs in
    with its own session, which is ended after the command.

    ```bash
    export AINARI_ADDRESS=http://127.0.0.1:11417
    export AINARI_USER=asdf
    export AINARI_PASSPHRASE=asdfasdf
    # optional, the default-project of the user is used, if not set
    export AINARI_PROJECT=my_project
    # optional, passphrase of the backups, see "Backups"
    export AINARI_BACKUP_PASSPHRASE=my-backup-passphrase
    ```

    Global flags, which are available for all commands:

    | Flag                 | Description                                                         |
    | -------------------- | ------------------------------------------------------------------- |
    | `--insecure`         | disable the tls-verification, for example for self-signed certificates |
    | `-j`, `--json_output`| print the output as json instead of a table, for example for `jq`  |

=== "Python-SDK"

    ```python
    from ainari_sdk import login

    context = login.request_context("http://127.0.0.1:11417", "asdf", "asdfasdf")
    ```

    The returned `context` is the first argument of all other functions. To disable the
    tls-verification, for example for self-signed certificates, add `verify_connection=False`:

    ```python
    context = login.request_context(address, user_id, passphrase, verify_connection=False)
    ```

    By default, the token is created for the default-project of the user. To use another project,
    to which the user is assigned, add `project_id`:

    ```python
    context = login.request_context(address, user_id, passphrase, project_id="my_project")
    ```

    The optional components omikuji and isekai have an empty address within the context, if
    they are not deployed (`context.omikuji_address`, `context.isekai_address`).

    The session should be ended with `login.logout(context)`, when the context is not needed
    anymore. Copies of the context, which are created with `dataclasses.replace`, share its
    session.

Each user has its own project `default-<USER_ID>`, in which the user is admin. The token is only
created, if the user is assigned to the requested project, and contains the role of the user
within this project. The role is one of `admin`, `member` or `observer`. Observers, which are not
admins, can only read resources. Creating, changing or deleting them is rejected with `403`.

!!! info "Invalidation of tokens"

    Besides its expiration, an access-token is rejected with `401`, as soon as

    - its session was ended by a logout, a logout everywhere or an admin,
    - its user was deleted or the admin-flag of the user was changed,
    - the user was added to or removed from a project, or its role within a project was changed,
    - the project of the token was deleted.

    Miko rejects it immediately, the other components within a few seconds. After a change of the
    projects or roles, the SDKs refresh the token automatically, which gets the current role. In
    all other cases a new login is required.

## Exceptions

=== "Python-SDK"

    Each of the used HTTP-error-codes results in a different exception:

    ```python
    from ainari_sdk import ainari_exceptions, image

    try:
        image.get_image(context, image_uuid)
    except ainari_exceptions.BadRequestException as e:        # 400
        print(e)
    except ainari_exceptions.UnauthorizedException as e:      # 401
        print(e)
    except ainari_exceptions.ForbiddenException as e:         # 403
        print(e)
    except ainari_exceptions.NotFoundException as e:          # 404
        print(e)
    except ainari_exceptions.LockedException as e:            # 423
        print(e)
    except ainari_exceptions.ConflictException as e:          # 409
        print(e)
    except ainari_exceptions.InternalServerErrorException:    # 500
        print("internal error")

    # example output:
    #
    # b"image with UUID '00000000-0000-0000-0000-000000000001' not found."
    ```

    !!! info

        The `InternalServerErrorException` doesn't contain a message. If this exception appears,
        you have to look into the logs of the server.

    !!! info

        A project, which is locked by a backup, a restore or an admin, rejects every change with
        `423` (see [Lock of a project](administration.md#lock-of-a-project)). The `LockedException` is a subclass of
        the `ConflictException`, so it is caught as conflict as well, if it isn't caught before.

=== "CLI"

    The CLI prints the status-code and the message of the error and exits with `1`:

    ```bash
    ainarictl secret generate my-secret

    status 423: err The project is locked by a backup or restore and can only be read at the moment.
    ```

## Token, endpoints and version

=== "CLI"

    ```bash
    # validate the own token and print its user-context
    ainarictl token validate

    # refresh the token of the session
    ainarictl token renew

    # end all sessions of the own user, like a logout on all devices
    ainarictl token revoke-all

    # addresses of the components
    ainarictl endpoints

    # version of the backend
    ainarictl get version
    ```

    example:

    ```bash
    ainarictl endpoints

    ┌─────────┬────────────────────────────────────────────────────────────────────────────────────────────┐
    │ HANAMI  │ {"internal_address":"http://hanami:10418","public_address":"http://127.0.0.1:11418"}       │
    │ OMAMORI │ {"internal_address":"http://omamori:10421","public_address":"http://127.0.0.1:11421"}      │
    │ RYOKAN  │ {"internal_address":"http://ryokan:10416","public_address":"http://127.0.0.1:11416"}       │
    │ TORII   │ {"internal_address":"http://torii-public:10419","public_address":"http://127.0.0.1:11419"} │
    └─────────┴────────────────────────────────────────────────────────────────────────────────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import common, login

    login.validate_token(context)     # {"context": {"user_id": "asdf", "is_admin": "true", ...}}
    login.renew_token(context)        # {"access_token": "eyJ0eXAi...", "refresh_token": ...}
    login.switch_project(context, "my_project")   # the session switches to another project
    login.logout(context)             # ends the session of the context
    login.logout_everywhere(context)  # ends all sessions of the own user
    login.get_endpoints(context)      # {"hanami": {"public_address": ..., "internal_address": ...}, ...}

    common.get_version(context, context.miko_address)

    # example-content of result:
    #
    # {
    #     "version": "unknown",
    #     "commit_hash": "",
    #     "timestamp": "2026-09-26 19:52:26"
    # }
    ```

    `renew_token` and `switch_project` update the token of the context and all of its copies. A
    session can switch to all projects, to which the user is assigned, and for admins also to all
    other projects. The logout everywhere doesn't stop running jobs, like backups.
