# Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#    http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

from typing import Optional

import requests
from . import ainari_exceptions
from . import ainari_request

# import base64
from .access_context import AccessContext


def request_context(address: str,
                    user_id: str,
                    passphrase: str,
                    verify_connection: bool = True,
                    project_id: Optional[str] = None) -> AccessContext:
    """
    Authenticates with the API and retrieves the necessary context for making subsequent requests.

    Args:
        address: The base URL of the API.
        user_id: The client ID for authentication.
        passphrase: The client secret for authentication.
        verify_connection: Whether to verify the SSL certificate (default: True).
        project_id: The project, for which the token is created. If not set, the default-project
            of the user is used.

    The login starts a session at the backend, which should be ended with `logout`, when the
    context is not needed anymore.

    Returns:
        AccessContext: An object containing the authentication token and endpoint addresses.

    Raises:
        ainari_exceptions.BadRequestException: If the response status code is 400.
        ainari_exceptions.UnauthorizedException: If the response status code is 401.
        ainari_exceptions.NotFoundException: If the response status code is 404.
        ainari_exceptions.ConflictException: If the response status code is 409.
        ainari_exceptions.InternalServerErrorException: If the response status code is 500.
    """
    auth_url = f'{address}/v1alpha/token'
    body = {
        "token_format": "jwt",
        "grant_type": "client_credentials",
        "client_id": user_id,
        "client_secret": passphrase,
    }
    if project_id is not None:
        body["project_id"] = project_id

    resp = requests.post(auth_url, data=body, verify=verify_connection)
    token = ""
    login_response = {}
    if resp.status_code == 200:
        login_response = resp.json()
        token = login_response["access_token"]
    if resp.status_code == 400:
        raise ainari_exceptions.BadRequestException(resp.content)
    if resp.status_code == 401:
        raise ainari_exceptions.UnauthorizedException(resp.content)
    if resp.status_code == 404:
        raise ainari_exceptions.NotFoundException(resp.content)
    if resp.status_code == 409:
        raise ainari_exceptions.ConflictException(resp.content)
    if resp.status_code == 500:
        raise ainari_exceptions.InternalServerErrorException()

    # Retrieve endpoint addresses
    path = "/v1alpha/endpoints"
    resp = ainari_request.send_get_request_without_context(token,
                                                           address,
                                                           path,
                                                           "",
                                                           verify=verify_connection)

    # Extract endpoint addresses from the response
    miko_address = address
    hanami_address = resp["hanami"]["public_address"]
    ryokan_address = resp["ryokan"]["public_address"]
    torii_address = resp["torii"]["public_address"]
    omamori_address = resp["omamori"]["public_address"]
    # omikuji is optional, so a deployment without it has no or an empty endpoint for it
    omikuji_address = resp.get("omikuji", {}).get("public_address", "")
    # isekai is optional as well, like omikuji
    isekai_address = resp.get("isekai", {}).get("public_address", "")

    # Create and return the context object. The access-token is refreshed automatically by all
    # requests of the context, until the maximal lifetime of the session is reached.
    context = AccessContext(token, miko_address, hanami_address,
                            ryokan_address, omamori_address, torii_address,
                            verify_connection, omikuji_address, isekai_address,
                            session=ainari_request.new_session(login_response))
    return context


def renew_token(context: AccessContext) -> dict:
    """
    Refreshes the access-token of the context with the refresh-grant. The context and all of its
    copies use the new token afterwards. A refresh is only possible until the end of the maximal
    lifetime of the session.

    Returns:
        dict: The response of the backend with the new tokens.
    """
    if context.session is None:
        raise ainari_exceptions.UnauthorizedException(b"The context has no session")
    with context.session.lock:
        return ainari_request.refresh_session(context)


def switch_project(context: AccessContext, project_id: str) -> dict:
    """
    Switches the session of the context to another project. Users can switch to all projects, to
    which they are assigned, and admins also to all other projects. The context and all of its
    copies use the token for the new project afterwards.

    Returns:
        dict: The response of the backend with the new tokens.
    """
    if context.session is None:
        raise ainari_exceptions.UnauthorizedException(b"The context has no session")
    with context.session.lock:
        return ainari_request.refresh_session(context, project_id)


def logout(context: AccessContext):
    """
    Ends the session of the context, so its tokens can't be used anymore. The logout is
    authenticated by the refresh-token, so it also works with an expired access-token.
    """
    if context.session is None or not context.session.refresh_token:
        return
    with context.session.lock:
        response = requests.delete(f'{context.miko_address}/v1alpha/token',
                                   json={"refresh_token": context.session.refresh_token},
                                   verify=context.verify_connection)
        ainari_request._handle_response(response)
        context.session.refresh_token = ""


def logout_everywhere(context: AccessContext):
    """
    Ends all sessions of the logins of the own user, also the one of this context. Running jobs,
    like backups, are not stopped.
    """
    path = "/v1alpha/token/all"
    ainari_request.send_delete_request(context, context.miko_address, path, "")


def validate_token(context: AccessContext) -> dict:
    """
    Checks the token of the given access-context and returns the user-context of the token.
    """
    path = "/v1alpha/token"
    return ainari_request.send_get_request(context,
                                           context.miko_address,
                                           path,
                                           "")


def get_endpoints(context: AccessContext) -> dict:
    """
    Returns the addresses of the components of the backend.
    """
    path = "/v1alpha/endpoints"
    return ainari_request.send_get_request(context,
                                           context.miko_address,
                                           path,
                                           "")
