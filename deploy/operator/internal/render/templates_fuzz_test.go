// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
//
// Licensed under the Apache License, Version 2.0 (the "License")
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//    http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

package render

import (
	"testing"
	"unicode/utf8"

	"github.com/BurntSushi/toml"
)

// FuzzTomlString checks, that the values of the CRD, which are written into the TOML-configs of
// the components, are read back unchanged and can't add own entries to the config.
func FuzzTomlString(f *testing.F) {
	for _, seed := range []string{"mysql", "ainari-db.svc", `a"b\c`, "line\nbreak\t\x7f", "ü€😀", `" injected = "x`} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, value string) {
		// the values of the CRD are always valid UTF-8, because kubernetes stores them as JSON
		if !utf8.ValidString(value) {
			t.Skip()
		}

		var config map[string]any
		if _, err := toml.Decode("value = "+tomlString(value), &config); err != nil {
			t.Fatalf("escaped value of %q is no valid TOML: %v", value, err)
		}
		if len(config) != 1 || config["value"] != value {
			t.Fatalf("value %q is read as %#v", value, config)
		}
	})
}
