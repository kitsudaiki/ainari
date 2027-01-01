# SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

from . import ainari_request
from .access_context import AccessContext


def create_network(context: AccessContext,
                   name: str,
                   subnet: str,
                   disable_encryption: bool = False) -> dict:
    """
    Creates a new network with the given name for the given subnet in CIDR-notation.

    The traffic between the virtual machines of the network on different hosts is encrypted,
    unless disable_encryption is set.
    """
    path = "/v1alpha/network"
    json_body = {
        "name": name,
        "subnet": subnet,
        "disable_encryption": disable_encryption,
    }
    return ainari_request.send_post_request(context,
                                            context.hanami_address,
                                            path,
                                            json_body)


def get_network(context: AccessContext,
                network_uuid: str) -> dict:
    path = f"/v1alpha/network/{network_uuid}"
    return ainari_request.send_get_request(context,
                                           context.hanami_address,
                                           path,
                                           "")


def list_networks(context: AccessContext) -> dict:
    path = "/v1alpha/network"
    return ainari_request.send_get_request(context,
                                           context.hanami_address,
                                           path,
                                           "")


def delete_network(context: AccessContext,
                   network_uuid: str):
    path = f"/v1alpha/network/{network_uuid}"
    ainari_request.send_delete_request(context,
                                       context.hanami_address,
                                       path,
                                       "")


def delete_all_networks(context: AccessContext):
    body = list_networks(context)["networks"]
    for entry in body:
        delete_network(context, entry["uuid"])
