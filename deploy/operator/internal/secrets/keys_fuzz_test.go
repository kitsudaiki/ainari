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

package secrets

import (
	"encoding/base64"
	"testing"
)

// FuzzKeyValidation checks the validation of the keys, which can be given by the user within
// existing secrets, so any value has to be handled without a panic.
func FuzzKeyValidation(f *testing.F) {
	f.Add("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=")
	f.Add("AAAA")
	f.Add("not base64")
	f.Add("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n")
	f.Fuzz(func(t *testing.T, value string) {
		_ = validateES384PEM(value)

		if validateKey(value) != nil {
			return
		}
		// a valid key can always be used as seed of the signing-key of the MLS-grants
		public, err := ed25519PublicKey(value)
		if err != nil {
			t.Fatalf("valid key %q is no valid seed: %v", value, err)
		}
		decoded, err := base64.StdEncoding.DecodeString(public)
		if err != nil || len(decoded) != keySize {
			t.Fatalf("public key %q of %q is invalid", public, value)
		}
	})
}
