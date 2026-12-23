# Network

Networks, floating IPs and network filters of the virtual machines and the proxies to reach them.
The login and the general behaviour of the CLI and the SDK are described in [CLI and
SDK](cli_sdk_docu.md).

## Networks

=== "CLI"

    ```bash
    ainarictl network create -s <SUBNET> <NAME>
    ainarictl network list
    ainarictl network get <NETWORK_UUID>
    ainarictl network delete <NETWORK_UUID>
    ```

    example:

    ```bash
    ainarictl network create -s 192.168.200.1/24 my-network

    ┌────────────┬──────────────────────────────────────┐
    │ CREATED AT │ 2026-09-26T20:03:31.734173936Z       │
    │ CREATED BY │ asdf                                 │
    │ NAME       │ my-network                           │
    │ SUBNET     │ 192.168.200.1/24                     │
    │ UPDATED AT │ 2026-09-26T20:03:31.734174146Z       │
    │ UPDATED BY │ asdf                                 │
    │ UUID       │ 1769874d-07e4-4bea-a11f-3ea09caa9ef4 │
    └────────────┴──────────────────────────────────────┘
    ```

    The first address of the subnet is the gateway of the virtual machines.

=== "Python-SDK"

    ```python
    from ainari_sdk import network

    result = network.create_network(context, "my-network", "192.168.200.1/24")

    network.list_networks(context)    # {"networks": [{"uuid": ..., "name": ..., "subnet": ...}]}
    network.get_network(context, network_uuid)
    network.delete_network(context, network_uuid)
    network.delete_all_networks(context)
    ```

## Floating IPs

Floating IPs make a virtual machine reachable from the network behind the uplink of the gateway.

=== "CLI"

    ```bash
    # reserve a free floating IP, or a specific one, and optionally attach it directly
    ainarictl floating_ip add -n <NAME> [-v <VIRTUAL_MACHINE_UUID>] [<FLOATING_IP>]

    ainarictl floating_ip attach <FLOATING_IP_UUID> <VIRTUAL_MACHINE_UUID>
    ainarictl floating_ip detach <FLOATING_IP_UUID>
    ainarictl floating_ip list
    ainarictl floating_ip get <FLOATING_IP_UUID>
    ainarictl floating_ip delete <FLOATING_IP_UUID>
    ```

    example:

    ```bash
    ainarictl floating_ip add -n my-fip

    ┌──────────────┬──────────────────────────────────────┐
    │ CREATED AT   │ 2026-09-26T20:03:31.786090618Z       │
    │ CREATED BY   │ asdf                                 │
    │ FLOATING IP  │ 10.0.0.4                             │
    │ INTERNAL IP  │ <nil>                                │
    │ NETWORK UUID │ <nil>                                │
    │ UPDATED AT   │ 2026-09-26T20:03:31.786090838Z       │
    │ UPDATED BY   │ asdf                                 │
    │ UUID         │ c4521f1a-fe9f-4eea-b146-e7cb66d59a54 │
    └──────────────┴──────────────────────────────────────┘

    ainarictl floating_ip attach c4521f1a-fe9f-4eea-b146-e7cb66d59a54 943e56bb-c6e4-4716-a26c-f1fd46a45618

    ┌──────────────┬──────────────────────────────────────┐
    │ CREATED AT   │ 2026-09-26T20:03:31.786090618Z       │
    │ CREATED BY   │ asdf                                 │
    │ FLOATING IP  │ 10.0.0.4                             │
    │ INTERNAL IP  │ 192.168.200.2                        │
    │ NETWORK UUID │ 1769874d-07e4-4bea-a11f-3ea09caa9ef4 │
    │ UPDATED AT   │ 2026-09-26T20:03:42.824349537Z       │
    │ UPDATED BY   │ asdf                                 │
    │ UUID         │ c4521f1a-fe9f-4eea-b146-e7cb66d59a54 │
    └──────────────┴──────────────────────────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import floating_ip

    # reserve and attach within one call
    result = floating_ip.create_floating_ip(context, "my-fip",
                                            virtual_machine_uuid=virtual_machine_uuid)

    # or reserve first and attach afterwards
    result = floating_ip.create_floating_ip(context, "my-fip")
    result = floating_ip.attach_floating_ip(context, result["uuid"], virtual_machine_uuid)

    floating_ip.detach_floating_ip(context, floating_ip_uuid)
    floating_ip.list_floating_ips(context)    # {"floating_ips": [...]}
    floating_ip.get_floating_ip(context, floating_ip_uuid)
    floating_ip.delete_floating_ip(context, floating_ip_uuid)
    floating_ip.delete_all_floating_ips(context)

    # example-content of result:
    #
    # {
    #     "uuid": "c4521f1a-fe9f-4eea-b146-e7cb66d59a54",
    #     "floating_ip": "10.0.0.4",
    #     "internal_ip": "192.168.200.2",
    #     "network_uuid": "1769874d-07e4-4bea-a11f-3ea09caa9ef4",
    #     ...
    # }
    ```

    A specific floating IP can be requested with `floating_ip="10.0.0.10"`.

## Network filters

Network filters restrict the traffic of a virtual machine. Every virtual machine has two of them,
one per direction:

- `ingress` filters the traffic towards the virtual machine by its **source** address
- `egress` filters the traffic, which the virtual machine sends, by its **destination** address

A filter consists of two include-lists, ip-ranges and ports. As long as a list is empty, it
allows everything. As soon as it has an entry, only the listed addresses or ports are allowed:

- An ip-range is a single address (`10.0.0.7`), a subnet in CIDR notation (`10.0.0.0/24`) or an
  explicit range (`10.0.0.5-10.0.0.9`). Ranges are stored in their shortest notation, so
  `10.0.0.0-10.0.0.255` becomes `10.0.0.0/24`, and can be removed with every notation, which
  covers the same addresses.
- A port is a single port (`22`) or an explicit range (`8000-8100`). A TCP- or UDP-packet is
  allowed, if its source- *or* its destination-port is listed. Traffic without ports, like ICMP,
  is only checked against the ip-ranges.

The filters are stateless, so the answers of an allowed connection have to be allowed in the
other direction of the virtual machine as well, if this direction is filtered too. A filter,
whose lists are both empty again, is removed. The filters of a virtual machine are deleted
together with the virtual machine.

=== "CLI"

    ```bash
    ainarictl network_filter add_ip_range <VIRTUAL_MACHINE_UUID> <DIRECTION> <IP_RANGE> [<IP_RANGE> ...]
    ainarictl network_filter remove_ip_range <VIRTUAL_MACHINE_UUID> <DIRECTION> <IP_RANGE> [<IP_RANGE> ...]
    ainarictl network_filter add_port <VIRTUAL_MACHINE_UUID> <DIRECTION> <PORT> [<PORT> ...]
    ainarictl network_filter remove_port <VIRTUAL_MACHINE_UUID> <DIRECTION> <PORT> [<PORT> ...]
    ainarictl network_filter list
    ainarictl network_filter get <VIRTUAL_MACHINE_UUID> <DIRECTION>
    ainarictl network_filter delete <VIRTUAL_MACHINE_UUID> <DIRECTION>
    ```

    `<DIRECTION>` is `ingress` or `egress`.

    example:

    ```bash
    ainarictl network_filter add_ip_range a49ee919-6546-4081-9ee0-11e89f23f826 egress 0.0.0.0/0 10.0.0.0-10.0.0.255

    ┌──────────────────────┬──────────────────────────────────────┐
    │ CREATED AT           │ 2026-10-03T19:05:17.536720096Z       │
    │ CREATED BY           │ asdf                                 │
    │ DIRECTION            │ egress                               │
    │ IP RANGES            │ [0.0.0.0/0 10.0.0.0/24]              │
    │ PORTS                │ []                                   │
    │ UPDATED AT           │ 2026-10-03T19:05:17.536720597Z       │
    │ UPDATED BY           │ asdf                                 │
    │ UUID                 │ b7814a3a-97d7-4455-83b8-807d35252158 │
    │ VIRTUAL MACHINE UUID │ a49ee919-6546-4081-9ee0-11e89f23f826 │
    └──────────────────────┴──────────────────────────────────────┘

    ainarictl network_filter add_port a49ee919-6546-4081-9ee0-11e89f23f826 ingress 22 8000-8100

    ┌──────────────────────┬──────────────────────────────────────┐
    │ CREATED AT           │ 2026-10-03T19:05:17.484982382Z       │
    │ CREATED BY           │ asdf                                 │
    │ DIRECTION            │ ingress                              │
    │ IP RANGES            │ []                                   │
    │ PORTS                │ [22 8000-8100]                       │
    │ UPDATED AT           │ 2026-10-03T19:05:17.484982933Z       │
    │ UPDATED BY           │ asdf                                 │
    │ UUID                 │ a899d8a6-1e42-4140-8ccc-161ea3036c11 │
    │ VIRTUAL MACHINE UUID │ a49ee919-6546-4081-9ee0-11e89f23f826 │
    └──────────────────────┴──────────────────────────────────────┘

    ainarictl network_filter delete a49ee919-6546-4081-9ee0-11e89f23f826 egress

    successfully deleted egress network filter of virtual machine 'a49ee919-6546-4081-9ee0-11e89f23f826'
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import network_filter

    result = network_filter.add_network_filter_ip_ranges(context, virtual_machine_uuid, "egress",
                                                         ["0.0.0.0/0", "10.0.0.0-10.0.0.255"])
    result = network_filter.delete_network_filter_ip_ranges(context, virtual_machine_uuid,
                                                            "egress", ["10.0.0.0/24"])
    result = network_filter.add_network_filter_ports(context, virtual_machine_uuid, "ingress",
                                                     ["22", "8000-8100"])
    result = network_filter.delete_network_filter_ports(context, virtual_machine_uuid, "ingress",
                                                        ["8000-8100"])

    network_filter.list_network_filters(context)    # {"network_filters": [...]}
    network_filter.get_network_filter(context, virtual_machine_uuid, "ingress")
    network_filter.delete_network_filter(context, virtual_machine_uuid, "ingress")
    network_filter.delete_all_network_filters(context)

    # example-content of result:
    #
    # {
    #     "uuid": "b7814a3a-97d7-4455-83b8-807d35252158",
    #     "virtual_machine_uuid": "a49ee919-6546-4081-9ee0-11e89f23f826",
    #     "direction": "egress",
    #     "ip_ranges": ["0.0.0.0/0", "10.0.0.0/24"],
    #     "ports": [],
    #     ...
    # }
    ```

    `get_network_filter` raises a `NotFoundException`, if the direction of the virtual machine
    has no filter.

## Proxies

Every virtual machine gets a proxy on the torii automatically, which forwards to its sakura-host.
The proxy has the UUID of its virtual machine, so its address `https://<vm-uuid>.<domain>:<port>`
shows, which virtual machine it reaches. It is the `torii_address` of the virtual machine.
All proxies share one port: torii picks the proxy of a connection by the server name of its
TLS-connection, without terminating it. So the address stays the same, when the virtual machine
is moved to another sakura-host, and the clients never see the sakura-host itself. The proxies are
created and deleted together with the virtual machines, so they can only be listed and read. This
is done over hanami, because the api of torii is only reachable within the cluster.

=== "CLI"

    ```bash
    ainarictl proxy list
    ainarictl proxy get <PROXY_UUID>
    ```

    example:

    ```bash
    ainarictl proxy list

    ┌─────────────────────────────────────────────────────────────────────┬───────────────────────┬──────────────────────────────────────┬──────────────────────────────────────┐
    │                               ADDRESS                               │     TARGET ADDRESS    │                 UUID                 │         VIRTUAL MACHINE UUID         │
    ├─────────────────────────────────────────────────────────────────────┼───────────────────────┼──────────────────────────────────────┼──────────────────────────────────────┤
    │ https://2310f0f6-f62f-439a-80c3-0f6ce9ba3bbd.ainari.localhost:10042 │ https://sakura:9443   │ 2310f0f6-f62f-439a-80c3-0f6ce9ba3bbd │ 2310f0f6-f62f-439a-80c3-0f6ce9ba3bbd │
    │ https://070af3fd-1a37-4546-b3e2-035e03b3bd65.ainari.localhost:10042 │ https://sakura-2:9443 │ 070af3fd-1a37-4546-b3e2-035e03b3bd65 │ 070af3fd-1a37-4546-b3e2-035e03b3bd65 │
    └─────────────────────────────────────────────────────────────────────┴───────────────────────┴──────────────────────────────────────┴──────────────────────────────────────┘
    ```

=== "Python-SDK"

    ```python
    from ainari_sdk import proxy

    proxy.list_proxys(context)    # {"proxys": [...]}
    proxy.get_proxy(context, proxy_uuid)
    ```
