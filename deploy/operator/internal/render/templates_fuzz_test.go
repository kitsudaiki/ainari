// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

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
