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

import threading
from dataclasses import dataclass, field
from typing import Optional


@dataclass
class TokenSession:
    """
    Session of a login, whose access-token is refreshed with the refresh-token. It is shared by all
    copies of an AccessContext, which are created with `dataclasses.replace`, so all of them use
    the current refresh-token.
    """
    refresh_token: str
    # unix-time, when the access-token expires
    expires_at: float = 0.0
    # unix-time, when the session ends and a new login is required
    session_expires_at: float = 0.0
    lock: threading.Lock = field(default_factory=threading.Lock, repr=False, compare=False)


@dataclass
class AccessContext:
    token: str
    miko_address: str
    hanami_address: str
    ryokan_adress: str
    omamori_address: str
    torii_address: str
    verify_connection: bool = True
    # omikuji is optional, so it is empty, if it is not deployed
    omikuji_address: str = ""
    # isekai is optional, so it is empty, if it is not deployed
    isekai_address: str = ""
    # session of the login, with which the access-token is refreshed. Without it, the token is
    # used as it is, like for a context with a token of another source.
    session: Optional[TokenSession] = field(default=None, repr=False, compare=False)
