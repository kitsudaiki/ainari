# Neko

Neko is the root-wrapper of sakura. It runs as root next to sakura and only executes the commands
of a fixed allow-list, like the NFS-mounts, the loop-devices and the LUKS-mappings of the volumes,
so sakura itself doesn't need any privileges for them. It has no config-file and is configured by
environment-variables.

- Neko is only reachable over its unix-socket, which only its owner and its group can use. The
  group has to be the one of the user of sakura.
- The key of a LUKS-volume is only given to cryptsetup over stdin and never written to a file or
  logged.
- Neko needs root with `CAP_SYS_ADMIN`, the loop-devices and `/dev/mapper/control`. Its mounts
  below `NEKO_VOLUME_PATH` have to propagate to sakura (`rshared`), and the devices of the
  LUKS-mappings have to be visible to sakura: the symlinks in `/dev/mapper` and the devices
  `/dev/dm-<n>` they point to, so sakura needs the `/dev` of the host.
- The NFS-exports of the onsen-hosts have to allow root of the sakura-hosts (`no_root_squash`),
  because neko opens the files of the volumes as root. Only cipher-text is stored in them.
- The NFS-exports are only mounted with `nosuid,nodev,noexec`, so setuid-binaries, device-files
  and executables of an export can't be used on the host.

| Variable           | Default                            | Description                                                              |
| ------------------ | ---------------------------------- | ------------------------------------------------------------------------ |
| `NEKO_SOCKET_PATH` | `/run/ainari/neko/neko.sock`       | Path of the unix-socket, the same as `volumes.neko_socket_path` of sakura |
| `NEKO_SOCKET_GID`  | –                                  | Group, which gets the socket, like the group of the user of sakura      |
| `NEKO_VOLUME_PATH` | `/var/lib/ainari/sakura/volumes`   | Directory of the NFS-mounts, the same as `volumes.mount_path` of sakura  |
