# SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

from . import ainari_request
from .access_context import AccessContext


def get_version(context: AccessContext,
                address: str) -> dict:
    path = "/v1alpha/version"
    return ainari_request.send_get_request(context,
                                           address,
                                           path,
                                           "")
