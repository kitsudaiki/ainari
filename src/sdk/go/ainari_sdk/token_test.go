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
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"sync"
	"testing"
)

// fakeMiko is a fake backend with a single session, whose tokens are numbered.
type fakeMiko struct {
	mutex sync.Mutex
	// number of the current token-pair
	issued int
	// lifetime of the access-tokens in seconds
	lifetime int
	// the current access-token is rejected, like after a change of the role of the user
	rejectCurrent bool
	// the session is ended, so it can't be refreshed anymore
	ended bool
	// requests of the protected endpoint and refreshes
	requests  int
	refreshes int
	// project of the last refresh
	project string
	// the logout-everywhere was called
	loggedOutEverywhere bool
}

func (m *fakeMiko) issue(w http.ResponseWriter) {
	m.issued++
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"access_token":    fmt.Sprintf("access-%d", m.issued),
		"token_type":      "bearer",
		"expires":         m.lifetime,
		"refresh_token":   fmt.Sprintf("refresh-%d", m.issued),
		"session_expires": 3600,
	})
}

func (m *fakeMiko) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	m.mutex.Lock()
	defer m.mutex.Unlock()

	switch {
	case r.Method == "POST" && r.URL.Path == "/v1alpha/token":
		_ = r.ParseForm()
		switch r.Form.Get("grant_type") {
		case "client_credentials":
			m.issue(w)
		case "refresh_token":
			if m.ended || r.Form.Get("refresh_token") != fmt.Sprintf("refresh-%d", m.issued) {
				w.WriteHeader(http.StatusUnauthorized)
				return
			}
			m.refreshes++
			m.project = r.Form.Get("project_id")
			m.rejectCurrent = false
			m.issue(w)
		}
	case r.Method == "DELETE" && r.URL.Path == "/v1alpha/token":
		var body map[string]string
		_ = json.NewDecoder(r.Body).Decode(&body)
		if body["refresh_token"] != fmt.Sprintf("refresh-%d", m.issued) {
			w.WriteHeader(http.StatusUnauthorized)
			return
		}
		m.ended = true
		w.WriteHeader(http.StatusNoContent)
	case r.Method == "DELETE" && r.URL.Path == "/v1alpha/token/all":
		m.loggedOutEverywhere = true
		m.ended = true
		w.WriteHeader(http.StatusNoContent)
	case r.URL.Path == "/v1alpha/endpoints":
		endpoint := map[string]string{"public_address": "http://" + r.Host}
		_ = json.NewEncoder(w).Encode(map[string]interface{}{
			"hanami": endpoint, "ryokan": endpoint, "torii": endpoint, "omamori": endpoint,
		})
	case r.URL.Path == "/v1alpha/protected":
		m.requests++
		valid := fmt.Sprintf("Bearer access-%d", m.issued)
		if m.ended || m.rejectCurrent || r.Header.Get("Authorization") != valid {
			w.WriteHeader(http.StatusUnauthorized)
			return
		}
		_ = json.NewEncoder(w).Encode(map[string]interface{}{"ok": true})
	default:
		w.WriteHeader(http.StatusNotFound)
	}
}

// startFakeMiko starts a fake backend and logs in, so the context has the first token-pair.
func startFakeMiko(t *testing.T, lifetime int) (*fakeMiko, AccessContext) {
	t.Helper()
	miko := &fakeMiko{lifetime: lifetime}
	server := httptest.NewServer(miko)
	t.Cleanup(server.Close)

	context, err := RequestContext(server.URL, "user", "passphrase", "", false)
	if err != nil {
		t.Fatal(err)
	}
	return miko, context
}

func getProtected(context AccessContext) (map[string]interface{}, error) {
	return SendGet(context, context.MikoAddress, "v1alpha/protected", map[string]interface{}{})
}

func TestRefreshBeforeExpiry(t *testing.T) {
	// the access-tokens expire within the refresh-margin, so every request refreshes before
	miko, context := startFakeMiko(t, 10)

	if _, err := getProtected(context); err != nil {
		t.Fatal(err)
	}
	if miko.refreshes != 1 || miko.requests != 1 {
		t.Errorf("expected 1 refresh before 1 request, got %d refreshes and %d requests", miko.refreshes, miko.requests)
	}

	// a copy of the context uses the refreshed token as well
	copied := context
	if _, err := getProtected(copied); err != nil {
		t.Fatal(err)
	}
	if miko.requests != 2 {
		t.Errorf("expected 2 requests, got %d", miko.requests)
	}
}

func TestNoRefreshWithLongLifetime(t *testing.T) {
	miko, context := startFakeMiko(t, 3600)
	for range 3 {
		if _, err := getProtected(context); err != nil {
			t.Fatal(err)
		}
	}
	if miko.refreshes != 0 {
		t.Errorf("expected no refresh, got %d", miko.refreshes)
	}
}

func TestRefreshOnUnauthorized(t *testing.T) {
	// the token is outdated before it expires, so it is refreshed after the 401 and the request
	// is repeated once
	miko, context := startFakeMiko(t, 3600)
	miko.rejectCurrent = true

	if _, err := getProtected(context); err != nil {
		t.Fatal(err)
	}
	if miko.refreshes != 1 || miko.requests != 2 {
		t.Errorf("expected 1 refresh and 2 requests, got %d refreshes and %d requests", miko.refreshes, miko.requests)
	}
}

func TestNoEndlessLoopWhenRefreshFails(t *testing.T) {
	// the session was ended, so the refresh fails and the request is not repeated
	miko, context := startFakeMiko(t, 3600)
	miko.ended = true

	_, err := getProtected(context)
	var requestError *RequestError
	if !errors.As(err, &requestError) || requestError.StatusCode != http.StatusUnauthorized {
		t.Errorf("expected the 401 of the request, got %v", err)
	}
	if miko.requests != 1 || miko.refreshes != 0 {
		t.Errorf("expected 1 request and no refresh, got %d requests and %d refreshes", miko.requests, miko.refreshes)
	}

	// also a token, which expires soon, can't be refreshed and the request is not sent
	miko2, context2 := startFakeMiko(t, 10)
	miko2.ended = true
	if _, err := getProtected(context2); err == nil {
		t.Error("expected an error, because the token can't be refreshed")
	}
	if miko2.requests != 0 {
		t.Errorf("expected no request, got %d", miko2.requests)
	}
}

func TestRenewSwitchAndLogout(t *testing.T) {
	miko, context := startFakeMiko(t, 3600)

	if _, err := RenewToken(context); err != nil {
		t.Fatal(err)
	}
	if _, err := SwitchProject(context, "other-project"); err != nil {
		t.Fatal(err)
	}
	if miko.refreshes != 2 || miko.project != "other-project" {
		t.Errorf("expected 2 refreshes into 'other-project', got %d into '%s'", miko.refreshes, miko.project)
	}
	if _, err := getProtected(context); err != nil {
		t.Fatal(err)
	}
	if SessionExpiresAt(context).IsZero() {
		t.Error("the end of the session is not set")
	}

	if err := Logout(context); err != nil {
		t.Fatal(err)
	}
	if !miko.ended {
		t.Error("the session was not ended")
	}
	// the context can't be used anymore, without an endless loop
	if _, err := getProtected(context); err == nil {
		t.Error("expected an error after the logout")
	}

	miko2, context2 := startFakeMiko(t, 3600)
	if _, err := LogoutEverywhere(context2); err != nil {
		t.Fatal(err)
	}
	if !miko2.loggedOutEverywhere {
		t.Error("the logout everywhere was not called")
	}
}
