# SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

from . import ainari_request
from .access_context import AccessContext


def get_host(context: AccessContext,
             host_uuid: str) -> dict:
    """
    Returns information of a sakura-host, which runs the virtual machines.
    """
    path = f"/v1alpha/host/{host_uuid}/admin"
    return ainari_request.send_get_request(context,
                                           context.hanami_address,
                                           path,
                                           "")


def list_hosts(context: AccessContext) -> dict:
    path = "/v1alpha/host/admin"
    return ainari_request.send_get_request(context,
                                           context.hanami_address,
                                           path,
                                           "")


def delete_host(context: AccessContext,
                host_uuid: str):
    path = f"/v1alpha/host/{host_uuid}/admin"
    ainari_request.send_delete_request(context,
                                       context.hanami_address,
                                       path,
                                       "")


def set_host_isolation(context: AccessContext,
                       host_uuid: str,
                       is_host_isolated: bool) -> dict:
    """
    Sets, if a sakura-host is isolated, so it is only used by the virtual machines of a single
    project. This is only possible, while no virtual machine runs on the host.
    """
    path = f"/v1alpha/host/{host_uuid}/isolation/admin"
    json_body = {
        "is_host_isolated": is_host_isolated,
    }
    return ainari_request.send_put_request(context,
                                           context.hanami_address,
                                           path,
                                           json_body)


def delete_all_hosts(context: AccessContext):
    body = list_hosts(context)["hosts"]
    for entry in body:
        delete_host(context, entry["uuid"])


def get_onsen_host(context: AccessContext,
                   host_uuid: str) -> dict:
    """
    Returns information of an onsen-host, which stores the images and snapshots.
    """
    path = f"/v1alpha/host/{host_uuid}/admin"
    return ainari_request.send_get_request(context,
                                           context.ryokan_adress,
                                           path,
                                           "")


def list_onsen_hosts(context: AccessContext) -> dict:
    path = "/v1alpha/host/admin"
    return ainari_request.send_get_request(context,
                                           context.ryokan_adress,
                                           path,
                                           "")


def set_onsen_host_backup_target(context: AccessContext,
                                 host_uuid: str,
                                 is_backup_target: bool) -> dict:
    """
    Sets, if an onsen-host is a backup-target, which only stores the backups of isekai and never
    normal images or snapshots. A host can only be marked, while no images or snapshots are stored
    on it, and only be unmarked, while no backups are stored on it.
    """
    path = f"/v1alpha/host/{host_uuid}/backup_target/admin"
    json_body = {
        "is_backup_target": is_backup_target,
    }
    return ainari_request.send_put_request(context,
                                           context.ryokan_adress,
                                           path,
                                           json_body)


def delete_onsen_host(context: AccessContext,
                      host_uuid: str):
    path = f"/v1alpha/host/{host_uuid}/admin"
    ainari_request.send_delete_request(context,
                                       context.ryokan_adress,
                                       path,
                                       "")


def delete_all_onsen_hosts(context: AccessContext):
    body = list_onsen_hosts(context)["hosts"]
    for entry in body:
        delete_onsen_host(context, entry["uuid"])
