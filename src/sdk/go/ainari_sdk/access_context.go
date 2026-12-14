/**
 * @author      Tobias Anker <tobias.anker@kitsunemimi.moe>
 *
 * @copyright   Apache License Version 2.0
 *
 *      Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
 *
 *      Licensed under the Apache License, Version 2.0 (the "License");
 *      you may not use this file except in compliance with the License.
 *      You may obtain a copy of the License at
 *
 *          http://www.apache.org/licenses/LICENSE-2.0
 *
 *      Unless required by applicable law or agreed to in writing, software
 *      distributed under the License is distributed on an "AS IS" BASIS,
 *      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 *      See the License for the specific language governing permissions and
 *      limitations under the License.
 */

package ainari_sdk

import (
	"sync"
	"time"
)

// refreshMargin is the time before the expiration of the access-token, in which it is refreshed
// before the next request.
const refreshMargin = 30 * time.Second

// tokenState holds the tokens of a session. It is shared by all copies of an AccessContext, which
// is passed by value, so a refreshed token is used by all of them.
type tokenState struct {
	mutex        sync.Mutex
	accessToken  string
	refreshToken string
	// expiresAt is the expiration of the access-token
	expiresAt time.Time
	// sessionExpiresAt is the end of the session, after which a new login is required
	sessionExpiresAt time.Time
}

type AccessContext struct {
	tokens              *tokenState
	MikoAddress         string
	HanamiAddress       string
	RyokanAddress       string
	OmamoriAddress      string
	OmikujiAddress      string
	IsekaiAddress       string
	ToriiAddress        string
	skipTlsVerification bool
}
