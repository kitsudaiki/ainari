// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

import (
	"net/url"
	"testing"
)

// FuzzLogListFilterQuery checks, that the filters of the log-lists arrive unchanged at omikuji,
// so a filter-value can't add other query-parameters to the request.
func FuzzLogListFilterQuery(f *testing.F) {
	f.Add("project-1", "asdf", "sakura-0", 10)
	f.Add("a&limit=1", "b=c", "#x ?y%", 0)
	f.Fuzz(func(t *testing.T, projectId, userId, hostName string, limit int) {
		filter := LogListFilter{ProjectId: projectId, UserId: userId, HostName: hostName, Limit: limit}
		query := prepareVars(filter.vars())

		values := url.Values{}
		if query != "" {
			var err error
			values, err = url.ParseQuery(query[1:])
			if err != nil {
				t.Fatalf("query %q of %#v is invalid: %v", query, filter, err)
			}
		}

		expected := map[string]string{"project_id": projectId, "user_id": userId, "host_name": hostName}
		for key, value := range expected {
			if values.Get(key) != value {
				t.Fatalf("%s %q is sent as %q in %q", key, value, values.Get(key), query)
			}
		}
		if limit > 0 && values.Get("limit") == "" {
			t.Fatalf("limit %d is missing in %q", limit, query)
		}
	})
}
