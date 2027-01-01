# Ryokan

The config is read from `/etc/ainari/ryokan.toml`. The path can be overwritten with the
environment-variable `CONFIG_FILE`.

## Options

### Root Configuration

| Parameter               | Type    | Default    | Description                                                                                        |
| ----------------------- | ------- | ---------- | -------------------------------------------------------------------------------------------------- |
| `debug`                 | boolean | _required_ | Enables debug mode for detailed logging and troubleshooting.                                       |
| `log_type` | string | `"stdout"` | Target of the logs: `"stdout"` or `"log_file"`. |
| `log_path` | string | `"/var/log/"` | Directory of the log-file `<service>.log`, if `log_type` is `"log_file"`. |
| `database_type` | string | _required_ | Type of the database, `"sqlite"` or `"mysql"`. It selects the group `sqlite` or `mysql`, which is used to connect to the database. |
| `skip_tls_verification` | boolean | `false`    | Set true to skip validation of https-connections, for example in case of self-singed certificates. |

### `api` Configuration

| Parameter       | Type    | Default    | Description                         |
| --------------- | ------- | ---------- | ----------------------------------- |
| `public_ip`     | string  | _required_ | IP address for public API access.   |
| `public_port`   | integer | _required_ | Port for public API access.         |
| `internal_ip`   | string  | _required_ | IP address for internal API access. |
| `internal_port` | integer | _required_ | Port for internal API access.       |

### `sqlite` Configuration

Required, if `database_type` is `"sqlite"`.

| Parameter   | Type   | Default    | Description                                                        |
| ----------- | ------ | ---------- | ------------------------------------------------------------------ |
| `file_path` | string | _required_ | Path to the database file, which is created, if it doesn't exist. |

### `mysql` Configuration

Required, if `database_type` is `"mysql"`. The password of the user is not part of the config, but
read from the env-variable `AINARI_MYSQL_PASSWORD`.

| Parameter  | Type    | Default    | Description                                                                          |
| ---------- | ------- | ---------- | ------------------------------------------------------------------------------------ |
| `host`     | string  | _required_ | Hostname or IP-address of the mysql-server.                                          |
| `port`     | integer | `3306`     | Port of the mysql-server.                                                            |
| `user`     | string  | _required_ | User to log into the mysql-server.                                                   |
| `database` | string  | _required_ | Name of the database. It has to exist already, but the tables are created by the service. |

### `miko` Configuration

| Parameter | Type   | Default    | Description                                                                                                                                                                |
| --------- | ------ | ---------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `address` | string | _required_ | Internal address of the [Miko](miko_config.md) service (its internal port). The tokens are verified with its keys and its revocation-state, which is only reachable there. |

### `storage` Configuration

| Parameter           | Type   | Default    | Description                                     |
| ------------------- | ------ | ---------- | ----------------------------------------------- |
| `tempfile_location` | string | _required_ | Directory where temporary files will be stored. |

### `object_store` Configuration

Optional, all options have defaults.

| Parameter         | Type    | Default      | Description                                                        |
| ----------------- | ------- | ------------ | ------------------------------------------------------------------ |
| `max_file_size`   | integer | `1073741824` | Maximum size of a single uploaded file of the object store in bytes. |
| `public_file_key` | string  | -            | Base64-encoded 256-bit key, which encrypts the public files of the object store. Without it, the public access is disabled. |

!!! warning

    Generate an own `public_file_key` with `openssl rand -base64 32` and keep it secret like the
    database-password. An invalid key stops ryokan at startup. A changed key makes the existing
    public files unreadable.

## Example

!!! info

    example config-file can be found in the repository under `example_configs/ainari/`

```toml
--8<-- "example_configs/ainari/ryokan.toml"
```
