# SPDX-FileCopyrightText: 2023 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

import requests
import json
import mimetypes
import os
import time
from typing import Callable, Optional
from requests_toolbelt import MultipartEncoder

from . import ainari_exceptions
from .access_context import AccessContext, TokenSession

# time in seconds before the expiration of the access-token, in which it is refreshed before the
# next request
REFRESH_MARGIN = 30


def apply_tokens(context: AccessContext, response: dict):
    """
    Takes over the tokens of a response of a login or a refresh into the context.

    Args:
        context: The AccessContext, whose tokens are replaced.
        response: The response of the backend with the new tokens.
    """
    now = time.time()
    context.token = response["access_token"]
    if context.session is not None and response.get("refresh_token"):
        context.session.refresh_token = response["refresh_token"]
        context.session.expires_at = now + response.get("expires", 0)
        context.session.session_expires_at = now + response.get("session_expires", 0)


def new_session(response: dict) -> TokenSession:
    """
    Creates the session of a login from its response.

    Args:
        response: The response of the login.

    Returns:
        TokenSession: The session with the refresh-token and the expiration-times.
    """
    now = time.time()
    return TokenSession(refresh_token=response.get("refresh_token", ""),
                        expires_at=now + response.get("expires", 0),
                        session_expires_at=now + response.get("session_expires", 0))


def refresh_session(context: AccessContext, project_id: Optional[str] = None) -> dict:
    """
    Requests a new access-token and a new refresh-token for the session of the context with the
    refresh-grant. The lock of the session has to be held by the caller.

    Args:
        context: The AccessContext, whose tokens are replaced.
        project_id: Project, to which the session switches. If not set, the session stays in its
            current project.

    Returns:
        dict: The response of the backend with the new tokens.

    Raises:
        ainari_exceptions.UnauthorizedException: If the context has no session or the backend
            refused the refresh, like at the end of the maximal lifetime of the session.
    """
    if context.session is None or not context.session.refresh_token:
        raise ainari_exceptions.UnauthorizedException(
            b"The context has no session, a new login is required")

    body = {
        "token_format": "jwt",
        "grant_type": "refresh_token",
        "refresh_token": context.session.refresh_token,
    }
    if project_id is not None:
        body["project_id"] = project_id
    response = requests.post(f'{context.miko_address}/v1alpha/token', data=body,
                             verify=context.verify_connection)
    tokens = json.loads(_handle_response(response))
    apply_tokens(context, tokens)
    return tokens


def _send(context: AccessContext, send: Callable[[str], requests.Response]) -> requests.Response:
    """
    Sends a request with a valid access-token of the context. The token is refreshed before, if
    it expires within the next 30 seconds. If the request is rejected with 401, like after a change
    of the role of the user, the token is refreshed and the request is repeated once. If the
    refresh fails, the response of the request is returned.

    Args:
        context: The AccessContext with the token and the session.
        send: Function, which sends the request with the given token.

    Returns:
        requests.Response: The response of the request.
    """
    session = context.session
    if session is not None and session.refresh_token:
        with session.lock:
            if session.expires_at - time.time() < REFRESH_MARGIN:
                refresh_session(context)

    used_token = context.token
    response = send(used_token)
    if response.status_code != 401 or session is None or not session.refresh_token:
        return response

    try:
        with session.lock:
            # another request of the same session can have refreshed the token in the meantime
            if context.token == used_token:
                refresh_session(context)
    except Exception:
        # without a refreshed token, the request is not repeated, so there is no endless loop
        return response
    return send(context.token)


def _headers(token: str, content_type: Optional[str] = None) -> dict:
    """
    Returns the headers of a request with the given token.
    """
    headers = {'Authorization': "Bearer " + token}
    if content_type is not None:
        headers['content-type'] = content_type
    return headers


def _handle_response(response) -> str:
    """
    Handles the HTTP response from a request.

    Args:
        response: The response object from the requests library.

    Returns:
        str: The content of the response as a string if successful.

    Raises:
        ainari_exceptions.BadRequestException: If the response status code is 400.
        ainari_exceptions.UnauthorizedException: If the response status code is 401.
        ainari_exceptions.ForbiddenException: If the response status code is 403.
        ainari_exceptions.NotFoundException: If the response status code is 404.
        ainari_exceptions.ConflictException: If the response status code is 409.
        ainari_exceptions.LockedException: If the response status code is 423.
        ainari_exceptions.InternalServerErrorException: If the response status code is 500.
    """
    if response.status_code >= 200 and response.status_code < 300:
        if len(response.content) == 0:
            return "{}"
        else:
            return response.content
    if response.status_code == 400:
        raise ainari_exceptions.BadRequestException(response.content)
    if response.status_code == 401:
        raise ainari_exceptions.UnauthorizedException(response.content)
    if response.status_code == 403:
        raise ainari_exceptions.ForbiddenException(response.content)
    if response.status_code == 404:
        raise ainari_exceptions.NotFoundException(response.content)
    if response.status_code == 409:
        raise ainari_exceptions.ConflictException(response.content)
    if response.status_code == 423:
        raise ainari_exceptions.LockedException(response.content)
    if response.status_code == 500:
        raise ainari_exceptions.InternalServerErrorException()


def send_post_request(context: AccessContext,
                      address: str,
                      path: str,
                      body: dict) -> dict:
    """
    Sends a POST request to the specified address and path with the given body.

    Args:
        context: The AccessContext object containing authentication and connection settings.
        address: The base URL of the API.
        path: The path to append to the base URL.
        body: The dictionary to be sent as the request body.

    Returns:
        dict: The parsed JSON response from the server.
    """
    body_str = json.dumps(body)
    url = f'{address}{path}'
    response = _send(context, lambda token: requests.post(
        url, data=body_str, headers=_headers(token, 'application/json'),
        verify=context.verify_connection))
    return json.loads(_handle_response(response))


def send_get_request(context: AccessContext,
                     address: str,
                     path: str,
                     values: str) -> dict:
    """
    Sends a GET request to the specified address and path with optional query parameters.

    Args:
        context: The AccessContext object containing authentication and connection settings.
        address: The base URL of the API.
        path: The path to append to the base URL.
        values: The query parameters to append to the URL.

    Returns:
        dict: The parsed JSON response from the server.
    """
    if values:
        url = f'{address}{path}?{values}'
    else:
        url = f'{address}{path}'

    response = _send(context, lambda token: requests.get(
        url, headers=_headers(token), verify=context.verify_connection))
    return json.loads(_handle_response(response))


def send_get_request_without_context(token: str,
                                     address: str,
                                     path: str,
                                     values: str,
                                     verify: bool) -> dict:
    """
    Sends a GET request to the specified address and path with optional query parameters,
    without using an AccessContext object.

    Args:
        token: The authentication token to use for the request.
        address: The base URL of the API.
        path: The path to append to the base URL.
        values: The query parameters to append to the URL.
        verify: Whether to verify the SSL certificate.

    Returns:
        dict: The parsed JSON response from the server.
    """
    if values:
        url = f'{address}{path}?{values}'
    else:
        url = f'{address}{path}'

    bearer_token = "Bearer " + token
    headers = {'Authorization': bearer_token}
    response = requests.get(url, headers=headers, verify=verify)
    return json.loads(_handle_response(response))


def send_put_request(context: AccessContext,
                     address: str,
                     path: str,
                     body: dict) -> dict:
    """
    Sends a PUT request to the specified address and path with the given body.

    Args:
        context: The AccessContext object containing authentication and connection settings.
        address: The base URL of the API.
        path: The path to append to the base URL.
        body: The dictionary to be sent as the request body.

    Returns:
        dict: The parsed JSON response from the server.
    """
    body_str = json.dumps(body)
    url = f'{address}{path}'
    response = _send(context, lambda token: requests.put(
        url, data=body_str, headers=_headers(token, 'application/json'),
        verify=context.verify_connection))
    return json.loads(_handle_response(response))


def send_delete_request(context: AccessContext,
                        address: str,
                        path: str,
                        values: str):
    """
    Sends a DELETE request to the specified address and path with optional query parameters.

    Args:
        context: The AccessContext object containing authentication and connection settings.
        address: The base URL of the API.
        path: The path to append to the base URL.
        values: The query parameters to append to the URL.
    """
    url = f'{address}{path}?{values}'
    response = _send(context, lambda token: requests.delete(
        url, headers=_headers(token), verify=context.verify_connection))
    _handle_response(response)


def send_delete_request_with_body(context: AccessContext,
                                  address: str,
                                  path: str,
                                  body: dict) -> dict:
    """
    Sends a DELETE request to the specified address and path with the given body. It is used by
    the endpoints, which describe what has to be removed in the body.

    Args:
        context: The AccessContext object containing authentication and connection settings.
        address: The base URL of the API.
        path: The path to append to the base URL.
        body: The dictionary to be sent as the request body.

    Returns:
        dict: The parsed JSON response from the server.
    """
    body_str = json.dumps(body)
    url = f'{address}{path}'
    response = _send(context, lambda token: requests.delete(
        url, data=body_str, headers=_headers(token, 'application/json'),
        verify=context.verify_connection))
    return json.loads(_handle_response(response))


def upload_file(context: AccessContext,
                address: str,
                path: str,
                form_fields: dict,
                file_path: str):
    """
    Uploads a file together with additional text-fields as multipart-form.

    Args:
        context: The AccessContext object containing authentication and connection settings.
        address: The base URL of the API.
        path: The path of the endpoint.
        form_fields: Text-fields of the form. Fields with value `None` are not sent.
        file_path: Path of the file, which is uploaded as field `file`.

    Returns:
        dict: The parsed JSON response from the server.

    Raises:
        requests.exceptions.RequestException: If there is an error during the upload.
    """
    url = f'{address}{path}'
    fields = {key: str(value) for key, value in form_fields.items() if value is not None}

    def send(token: str) -> requests.Response:
        # the file is opened again for a repeated request, so it is sent completely again
        with open(file_path, 'rb') as f:
            # the content-type is taken from the extension, like a browser does, so a public file
            # of the object store can be shown in the browser
            content_type = mimetypes.guess_type(file_path)[0] or 'application/octet-stream'
            encoder = MultipartEncoder(
                fields={**fields, 'file': (os.path.basename(file_path), f, content_type)})
            # the file is streamed by the encoder, so it has to stay open until the upload is done
            return requests.post(url, data=encoder,
                                 headers=_headers(token, encoder.content_type),
                                 verify=context.verify_connection)

    return json.loads(_handle_response(_send(context, send)))


def download_file(context: AccessContext,
                  address: str,
                  path: str,
                  values: str,
                  target_path: str):
    """
    Downloads the content of a GET-request into a local file, which is streamed, so also large
    files are not held in memory.

    Args:
        context: The AccessContext object containing authentication and connection settings.
        address: The base URL of the API.
        path: The path of the endpoint.
        values: The already encoded query parameters.
        target_path: Path of the local file, which is overwritten, if it exists.
    """
    url = f'{address}{path}?{values}' if values else f'{address}{path}'
    response = _send(context, lambda token: requests.get(
        url, headers=_headers(token), verify=context.verify_connection, stream=True))
    if response.status_code < 200 or response.status_code >= 300:
        _handle_response(response)
    with open(target_path, 'wb') as f:
        for chunk in response.iter_content(chunk_size=1024 * 1024):
            f.write(chunk)
