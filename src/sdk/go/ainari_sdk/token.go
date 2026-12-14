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
	"errors"
	"fmt"
	"net/http"
	"net/url"
	"time"
)

// RequestContext authenticates at the backend and returns the context for all further requests.
// The access-token is scoped to the project with the ID projectId. If projectId is empty, the
// default-project of the user is used. The login starts a session at the backend, whose
// access-token is refreshed automatically by all requests of the context, until the maximal
// lifetime of the session is reached. The session should be ended with Logout, when the context is
// not needed anymore.
// The skipTlsVerification parameter allows bypassing TLS verification for testing or development
// purposes.
func RequestContext(address, user, passphrase, projectId string, skipTlsVerification bool) (AccessContext, error) {
	var context AccessContext

	// create OAuth2 request body
	form := url.Values{}
	form.Set("token_format", "jwt")
	form.Set("grant_type", "client_credentials")
	form.Set("client_id", user)
	form.Set("client_secret", passphrase)
	if projectId != "" {
		form.Set("project_id", projectId)
	}

	// authenticate at the server
	content, err := sendAuthRequest(address, "v1alpha/token", form.Encode(), skipTlsVerification)
	if err != nil {
		return context, err
	}
	tokens := &tokenState{}
	if err := tokens.apply(content); err != nil {
		return context, err
	}

	// request list of endpoints of the infrastructure
	resp, err := sendGenericRequest(address, tokens.accessToken, "GET", "v1alpha/endpoints", nil, skipTlsVerification)
	if err != nil {
		return context, err
	}

	// get endponts from the response
	hanamiAddr := resp["hanami"].(map[string]interface{})
	ryokanAddr := resp["ryokan"].(map[string]interface{})
	toriiAddr := resp["torii"].(map[string]interface{})
	omamoriAddr := resp["omamori"].(map[string]interface{})
	// omikuji is optional, so a deployment without it has no or an empty endpoint for it
	omikujiAddr, _ := resp["omikuji"].(map[string]interface{})
	// isekai is optional as well, like omikuji
	isekaiAddr, _ := resp["isekai"].(map[string]interface{})

	// fill context
	context.tokens = tokens
	context.MikoAddress = address
	context.HanamiAddress = hanamiAddr["public_address"].(string)
	context.RyokanAddress = ryokanAddr["public_address"].(string)
	context.OmamoriAddress = omamoriAddr["public_address"].(string)
	context.OmikujiAddress, _ = omikujiAddr["public_address"].(string)
	context.IsekaiAddress, _ = isekaiAddr["public_address"].(string)
	context.ToriiAddress = toriiAddr["public_address"].(string)
	context.skipTlsVerification = skipTlsVerification

	return context, nil
}

// apply takes over the tokens of a response of the login or a refresh. The mutex has to be held
// by the caller, if the state is already shared.
func (s *tokenState) apply(content map[string]interface{}) error {
	accessToken, ok := content["access_token"].(string)
	if !ok || accessToken == "" {
		return errors.New("the response of the backend contains no access-token")
	}
	now := time.Now()
	s.accessToken = accessToken
	if refreshToken, ok := content["refresh_token"].(string); ok {
		s.refreshToken = refreshToken
	}
	if expires, ok := content["expires"].(float64); ok {
		s.expiresAt = now.Add(time.Duration(expires) * time.Second)
	}
	if sessionExpires, ok := content["session_expires"].(float64); ok {
		s.sessionExpiresAt = now.Add(time.Duration(sessionExpires) * time.Second)
	}
	return nil
}

// token returns a valid access-token of the context. It is refreshed before, if it expires within
// the next 30 seconds.
func (c AccessContext) token() (string, error) {
	if c.tokens == nil {
		return "", nil
	}
	c.tokens.mutex.Lock()
	defer c.tokens.mutex.Unlock()

	if c.tokens.refreshToken != "" && time.Until(c.tokens.expiresAt) < refreshMargin {
		if _, err := c.refreshLocked(""); err != nil {
			return "", err
		}
	}
	return c.tokens.accessToken, nil
}

// refreshAfterRejection refreshes the access-token, after a request with it was rejected with
// 401, like after a change of the role of the user, which makes the token outdated before it
// expires. If another request has already refreshed the token in the meantime, the current token
// is used without a new refresh.
func (c AccessContext) refreshAfterRejection(rejectedToken string) (string, error) {
	if c.tokens == nil {
		return "", errors.New("the context has no session")
	}
	c.tokens.mutex.Lock()
	defer c.tokens.mutex.Unlock()

	if c.tokens.accessToken == rejectedToken {
		if _, err := c.refreshLocked(""); err != nil {
			return "", err
		}
	}
	return c.tokens.accessToken, nil
}

// refreshLocked requests a new access-token and a new refresh-token for the session with the
// refresh-grant. With a projectId, the session switches to this project. The mutex of the tokens
// has to be held by the caller.
func (c AccessContext) refreshLocked(projectId string) (map[string]interface{}, error) {
	if c.tokens.refreshToken == "" {
		return nil, errors.New("the context has no refresh-token, a new login is required")
	}

	form := url.Values{}
	form.Set("token_format", "jwt")
	form.Set("grant_type", "refresh_token")
	form.Set("refresh_token", c.tokens.refreshToken)
	if projectId != "" {
		form.Set("project_id", projectId)
	}

	content, err := sendAuthRequest(c.MikoAddress, "v1alpha/token", form.Encode(), c.skipTlsVerification)
	if err != nil {
		return content, fmt.Errorf("failed to refresh the token, a new login is required: %w", err)
	}
	if err := c.tokens.apply(content); err != nil {
		return content, err
	}
	return content, nil
}

// withToken runs a request with a valid access-token of the context. If the request is rejected
// with 401, the token is refreshed and the request is repeated once. If the refresh fails, the
// error of the request is returned.
func withToken(context AccessContext, request func(token string) (map[string]interface{}, error)) (map[string]interface{}, error) {
	token, err := context.token()
	if err != nil {
		return map[string]interface{}{}, err
	}

	result, err := request(token)
	var requestError *RequestError
	if !errors.As(err, &requestError) || requestError.StatusCode != http.StatusUnauthorized {
		return result, err
	}
	if context.tokens == nil || context.tokens.refreshToken == "" {
		return result, err
	}

	newToken, refreshErr := context.refreshAfterRejection(token)
	if refreshErr != nil {
		return result, err
	}
	return request(newToken)
}

// RenewToken refreshes the access-token of the context with the refresh-grant. The context and
// all of its copies use the new token afterwards. A refresh is only possible until the end of
// the maximal lifetime of the session.
func RenewToken(context AccessContext) (map[string]interface{}, error) {
	if context.tokens == nil {
		return nil, errors.New("the context has no session")
	}
	context.tokens.mutex.Lock()
	defer context.tokens.mutex.Unlock()
	return context.refreshLocked("")
}

// SwitchProject switches the session of the context to another project. Users can switch to all
// projects, to which they are assigned, and admins also to all other projects. The context and all
// of its copies use the token for the new project afterwards.
func SwitchProject(context AccessContext, projectId string) (map[string]interface{}, error) {
	if projectId == "" {
		return nil, errors.New("the project-id is empty")
	}
	if context.tokens == nil {
		return nil, errors.New("the context has no session")
	}
	context.tokens.mutex.Lock()
	defer context.tokens.mutex.Unlock()
	return context.refreshLocked(projectId)
}

// Logout ends the session of the context, so its tokens can't be used anymore.
func Logout(context AccessContext) error {
	if context.tokens == nil {
		return errors.New("the context has no session")
	}
	context.tokens.mutex.Lock()
	defer context.tokens.mutex.Unlock()
	if context.tokens.refreshToken == "" {
		return nil
	}

	// the logout is authenticated by the refresh-token, so it also works with an expired
	// access-token
	jsonBody := map[string]interface{}{
		"refresh_token": context.tokens.refreshToken,
	}
	_, err := sendGenericRequest(context.MikoAddress, "", "DELETE", "v1alpha/token", &jsonBody, context.skipTlsVerification)
	if err != nil {
		return err
	}
	context.tokens.accessToken = ""
	context.tokens.refreshToken = ""
	return nil
}

// LogoutEverywhere ends all sessions of the logins of the own user, also the one of this
// context. Running jobs, like backups, are not stopped.
func LogoutEverywhere(context AccessContext) (map[string]interface{}, error) {
	vars := map[string]interface{}{}
	return SendDelete(context, context.MikoAddress, "v1alpha/token/all", vars)
}

// SessionExpiresAt returns the end of the session of the context, after which a new login is
// required.
func SessionExpiresAt(context AccessContext) time.Time {
	if context.tokens == nil {
		return time.Time{}
	}
	context.tokens.mutex.Lock()
	defer context.tokens.mutex.Unlock()
	return context.tokens.sessionExpiresAt
}

// ValidateToken checks the token of the current access-context and returns the user-context, which
// belongs to the token.
func ValidateToken(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/token"
	vars := map[string]interface{}{}
	return SendGet(context, context.MikoAddress, path, vars)
}

// GetEndpoints returns the addresses of the components of the backend.
func GetEndpoints(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/endpoints"
	vars := map[string]interface{}{}
	return SendGet(context, context.MikoAddress, path, vars)
}
