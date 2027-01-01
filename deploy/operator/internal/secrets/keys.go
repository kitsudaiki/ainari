// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package secrets

import (
	"crypto/ecdsa"
	"crypto/ed25519"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/x509"
	"encoding/base64"
	"encoding/pem"
	"fmt"
)

// keySize is the size of all generated keys and of the keys, which are given as base64-encoded
// 32 bytes.
const keySize = 32

// randomBytes returns keySize random bytes.
func randomBytes() []byte {
	key := make([]byte, keySize)
	// never fails, see the documentation of crypto/rand
	_, _ = rand.Read(key)
	return key
}

// generatePassword returns a random password, which only consists of letters, digits, '-' and
// '_', so it can be used in configs and shell-scripts without escaping.
func generatePassword() string {
	return base64.RawURLEncoding.EncodeToString(randomBytes())
}

// generateKey returns a random key of keySize bytes in standard base64-encoding.
func generateKey() string {
	return base64.StdEncoding.EncodeToString(randomBytes())
}

// decodeKey decodes a base64-encoded key of keySize bytes.
func decodeKey(encoded string) ([]byte, error) {
	key, err := base64.StdEncoding.DecodeString(encoded)
	if err != nil {
		return nil, fmt.Errorf("not a valid base64-encoded string")
	}
	if len(key) != keySize {
		return nil, fmt.Errorf("expected %d bytes, got %d", keySize, len(key))
	}
	return key, nil
}

// ed25519PublicKey derives the public key of an Ed25519 private key, which is given as its seed.
func ed25519PublicKey(seed string) (string, error) {
	decoded, err := decodeKey(seed)
	if err != nil {
		return "", err
	}
	public := ed25519.NewKeyFromSeed(decoded).Public().(ed25519.PublicKey)
	return base64.StdEncoding.EncodeToString(public), nil
}

// generateES384PEM returns a new ECDSA P-384 private key as PKCS#8 PEM.
func generateES384PEM() string {
	// never fails with crypto/rand as source
	private, _ := ecdsa.GenerateKey(elliptic.P384(), rand.Reader)
	der, _ := x509.MarshalPKCS8PrivateKey(private)
	return string(pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: der}))
}

// validateES384PEM checks, if a value is an ECDSA P-384 private key as PKCS#8 PEM.
func validateES384PEM(value string) error {
	block, _ := pem.Decode([]byte(value))
	if block == nil || block.Type != "PRIVATE KEY" {
		return fmt.Errorf("not a PEM-encoded private key")
	}
	key, err := x509.ParsePKCS8PrivateKey(block.Bytes)
	if err != nil {
		return fmt.Errorf("not a valid PKCS#8 private key")
	}
	if ecKey, ok := key.(*ecdsa.PrivateKey); !ok || ecKey.Curve != elliptic.P384() {
		return fmt.Errorf("not an ECDSA P-384 private key")
	}
	return nil
}
