# Miko

The config is read from `/etc/ainari/miko.toml`. The path can be overwritten with the
environment-variable `CONFIG_FILE`.

## Options

### Root Configuration

| Parameter  | Type    | Default    | Description                                                                                   |
| ---------- | ------- | ---------- | --------------------------------------------------------------------------------------------- |
| `debug`    | boolean | _required_ | Enables debug mode for detailed logging and troubleshooting.                                  |
| `log_type` | string | `"stdout"` | Target of the logs: `"stdout"` or `"log_file"`. |
| `log_path` | string | `"/var/log/"` | Directory of the log-file `<service>.log`, if `log_type` is `"log_file"`. |
| `database_type` | string | _required_ | Type of the database, `"sqlite"` or `"mysql"`. It selects the group `sqlite` or `mysql`, which is used to connect to the database. |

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

### `auth` Configuration

| Parameter                  | Type           | Default    | Description                                                                                                                                                     |
| -------------------------- | -------------- | ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `signing_key_path`         | string         | _required_ | Path to the private key (PKCS#8 PEM), which signs the tokens. See [Token-Signing-Key](token_signing_key.md).                                                    |
| `signing_algorithm`        | string         | `ES384`    | Algorithm of the tokens: `ES384`, `EdDSA` or `RS512`. Has to match the signing-key.                                                                             |
| `verification_keys`        | list of tables | `[]`       | Additional public keys, which are only used to verify tokens. See below.                                                                                        |
| `access_token_expire_time` | integer        | `300`      | Lifetime of the access-tokens in seconds. They are renewed with the refresh-token.                                                                              |
| `max_session_lifetime`     | integer        | `21600`    | Maximal lifetime of a session in seconds, after which a new login is required.                                                                                  |
| `max_job_session_lifetime` | integer        | `21600`    | Maximal lifetime of the session of a job (e.g. a backup) in seconds. Longer jobs fail, when their tokens expire.                                                |
| `revocation_sync_interval` | integer        | `5`        | Seconds between two requests of the revocation-state by the other components. Ended sessions and changed roles are rejected by all components within this time. |
| `mfa_required`             | string         | `none`     | Users, for which the multi-factor authentication is mandatory: `none`, `admins` or `all`. Users without a method have to enroll one at their next login.          |
| `mfa_issuer`               | string         | `ainari`   | Name of the service in the authenticator apps of the users.                                                                                                     |
| `mfa_challenge_lifetime`   | integer        | `300`      | Seconds, until the `mfa_token` of the first step of a login with multi-factor authentication expires.                                                           |
| `mfa_max_failed_attempts`  | integer        | `5`        | Wrong codes per login and per method, before the login has to be started again and the method is locked.                                                        |
| `mfa_lockout_time`         | integer        | `300`      | Seconds, which a method stays locked after too many wrong codes.                                                                                                |

Each entry of `verification_keys` has the parameters:

| Parameter   | Type   | Default    | Description                                                 |
| ----------- | ------ | ---------- | ----------------------------------------------------------- |
| `path`      | string | _required_ | Path to the public key (PEM).                               |
| `algorithm` | string | _required_ | Algorithm of the tokens of this key: `ES384`, `EdDSA` or `RS512`. |

```toml
[[auth.verification_keys]]
path = "/etc/ainari/old_token_key.pub.pem"
algorithm = "EdDSA"
```

### `endpoints` Configuration

All four endpoints are required. Each of them has the same two parameters:

| Parameter          | Type   | Default    | Description                           |
| ------------------ | ------ | ---------- | ------------------------------------- |
| `public_address`   | string | _required_ | Public address of the service.        |
| `internal_address` | string | _required_ | Internal address of the service.      |

| Section              | Service                    |
| -------------------- | -------------------------- |
| `endpoints.hanami`   | [Hanami](hanami_config.md) |
| `endpoints.ryokan`   | [Ryokan](ryokan_config.md) |
| `endpoints.torii`    | [Torii](torii_config.md)   |
| `endpoints.omamori`  | [Omamori](omamori_config.md) |

## Example

!!! info

    example config-file can be found in the repository under `example_configs/ainari/`

```toml
--8<-- "example_configs/ainari/miko.toml"
```
