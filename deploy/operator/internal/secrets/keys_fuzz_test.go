// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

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
