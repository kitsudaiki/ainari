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

"""
Tests of the refresh of the access-tokens of the SDK against a fake backend.

Run with `python3 -m unittest discover tests` in `src/sdk/python/ainari_sdk`.
"""

import json
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs

from ainari_sdk import ainari_exceptions, ainari_request, login


class FakeMiko:
    """
    State of a fake backend with a single session, whose tokens are numbered.
    """

    def __init__(self, lifetime: int):
        self.lifetime = lifetime
        self.issued = 0
        self.reject_current = False
        self.ended = False
        self.requests = 0
        self.refreshes = 0
        self.project = None
        self.logged_out_everywhere = False

    def issue(self) -> dict:
        self.issued += 1
        return {
            "access_token": f"access-{self.issued}",
            "token_type": "bearer",
            "expires": self.lifetime,
            "refresh_token": f"refresh-{self.issued}",
            "session_expires": 3600,
        }


def handler_for(miko: FakeMiko):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def reply(self, status: int, body=None):
            data = json.dumps(body).encode() if body is not None else b""
            self.send_response(status)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def body(self) -> bytes:
            return self.rfile.read(int(self.headers.get("Content-Length", 0)))

        def do_POST(self):
            form = {key: values[0] for key, values in parse_qs(self.body().decode()).items()}
            if form.get("grant_type") == "client_credentials":
                return self.reply(200, miko.issue())
            if miko.ended or form.get("refresh_token") != f"refresh-{miko.issued}":
                return self.reply(401)
            miko.refreshes += 1
            miko.project = form.get("project_id")
            miko.reject_current = False
            return self.reply(200, miko.issue())

        def do_DELETE(self):
            if self.path.startswith("/v1alpha/token/all"):
                miko.logged_out_everywhere = True
                miko.ended = True
                return self.reply(204)
            body = json.loads(self.body() or b"{}")
            if body.get("refresh_token") != f"refresh-{miko.issued}":
                return self.reply(401)
            miko.ended = True
            return self.reply(204)

        def do_GET(self):
            address = f"http://{self.headers['Host']}"
            if self.path.startswith("/v1alpha/endpoints"):
                endpoint = {"public_address": address}
                return self.reply(200, {"hanami": endpoint, "ryokan": endpoint,
                                        "torii": endpoint, "omamori": endpoint})
            miko.requests += 1
            valid = f"Bearer access-{miko.issued}"
            if miko.ended or miko.reject_current or self.headers.get("Authorization") != valid:
                return self.reply(401)
            return self.reply(200, {"ok": True})

    return Handler


class TokenRefreshTest(unittest.TestCase):

    def start(self, lifetime: int):
        miko = FakeMiko(lifetime)
        server = ThreadingHTTPServer(("127.0.0.1", 0), handler_for(miko))
        threading.Thread(target=server.serve_forever, daemon=True).start()
        # the cleanups run in reverse order, so the server is stopped before its socket is closed
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        address = f"http://127.0.0.1:{server.server_address[1]}"
        context = login.request_context(address, "user", "passphrase")
        return miko, context

    def get_protected(self, context) -> dict:
        return ainari_request.send_get_request(context, context.miko_address,
                                               "/v1alpha/protected", "")

    def test_refresh_before_expiry(self):
        # the access-tokens expire within the refresh-margin, so every request refreshes before
        miko, context = self.start(10)
        self.get_protected(context)
        self.assertEqual((miko.refreshes, miko.requests), (1, 1))

    def test_no_refresh_with_long_lifetime(self):
        miko, context = self.start(3600)
        for _ in range(3):
            self.get_protected(context)
        self.assertEqual(miko.refreshes, 0)

    def test_refresh_on_unauthorized(self):
        # the token is outdated before it expires, so it is refreshed after the 401 and the
        # request is repeated once
        miko, context = self.start(3600)
        miko.reject_current = True
        self.get_protected(context)
        self.assertEqual((miko.refreshes, miko.requests), (1, 2))

    def test_no_endless_loop_when_refresh_fails(self):
        # the session was ended, so the refresh fails and the request is not repeated
        miko, context = self.start(3600)
        miko.ended = True
        with self.assertRaises(ainari_exceptions.UnauthorizedException):
            self.get_protected(context)
        self.assertEqual((miko.requests, miko.refreshes), (1, 0))

        # a token, which expires soon and can't be refreshed, is not sent at all
        miko, context = self.start(10)
        miko.ended = True
        with self.assertRaises(ainari_exceptions.UnauthorizedException):
            self.get_protected(context)
        self.assertEqual(miko.requests, 0)

    def test_context_without_session(self):
        # a token without session is used as it is and not refreshed
        miko, context = self.start(3600)
        context.session = None
        miko.reject_current = True
        with self.assertRaises(ainari_exceptions.UnauthorizedException):
            self.get_protected(context)
        self.assertEqual((miko.requests, miko.refreshes), (1, 0))

    def test_renew_switch_and_logout(self):
        miko, context = self.start(3600)
        login.renew_token(context)
        login.switch_project(context, "other-project")
        self.assertEqual((miko.refreshes, miko.project), (2, "other-project"))
        self.get_protected(context)

        login.logout(context)
        self.assertTrue(miko.ended)
        with self.assertRaises(ainari_exceptions.UnauthorizedException):
            self.get_protected(context)

        miko, context = self.start(3600)
        login.logout_everywhere(context)
        self.assertTrue(miko.logged_out_everywhere)


if __name__ == "__main__":
    unittest.main()
