// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

// Package secrets generates the keys and passwords of an ainari-stack. Every one of them is
// created once in a secret of the namespace, which is never changed afterwards (see Store). The
// pods read most of them directly from these secrets, only the values, which have to be part of
// a config, are handed to the renderer.
package secrets

// Values contains the secret values, which the renderer writes into the configs.
type Values struct {
	// public key, which belongs to MLSGrantSigningKey, base64-encoded
	MLSGrantPublicKey string

	// key of omamori, which is part of its config
	OmamoriEncryptionKey string
}
