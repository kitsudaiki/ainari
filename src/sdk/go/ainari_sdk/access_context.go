// SPDX-FileCopyrightText: 2023 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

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
