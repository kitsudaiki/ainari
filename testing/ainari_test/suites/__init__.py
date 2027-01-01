# SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

"""
All suites of the local setup in the order, in which they run. A new suite is a module with a
`suite = Suite(...)`, which is added to this list.
"""

from . import (auth, backups, cleanup, floating_ips, host_isolation, hosts, migration,
               network_filters, networking, objects, power, projects, proxies, resources, snapshots,
               ssh, tasks, users, virtual_machines, volumes)

ALL_SUITES = [
    auth.suite,
    hosts.suite,
    resources.suite,
    volumes.suite,
    objects.suite,
    host_isolation.suite,
    virtual_machines.suite,
    proxies.suite,
    floating_ips.suite,
    ssh.suite,
    networking.suite,
    network_filters.suite,
    users.suite,
    projects.suite,
    power.suite,
    snapshots.suite,
    tasks.suite,
    backups.suite,
    migration.suite,
    cleanup.suite,
]
