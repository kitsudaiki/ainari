# SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

from . import ainari_request
from .access_context import AccessContext


# The proxies are stored in the torii at the edge, whose api is only reachable within the
# cluster, so they are read over the hanami. They are created and deleted by the hanami together
# with the virtual machines.


def get_proxy(context: AccessContext,
              proxy_uuid: str) -> dict:
    path = f"/v1alpha/proxy/{proxy_uuid}"
    return ainari_request.send_get_request(context,
                                           context.hanami_address,
                                           path,
                                           "")


def list_proxys(context: AccessContext) -> dict:
    path = "/v1alpha/proxy"
    return ainari_request.send_get_request(context,
                                           context.hanami_address,
                                           path,
                                           "")
