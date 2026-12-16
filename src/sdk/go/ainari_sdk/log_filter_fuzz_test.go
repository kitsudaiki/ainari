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
