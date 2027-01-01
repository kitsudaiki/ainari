// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

import (
	"fmt"
)

// UploadPublicKey uploads a new ssh-public-key to omamori. The fingerprint of the key is
// calculated by the backend and doesn't have to be provided here.
func UploadPublicKey(context AccessContext, publicKeyName, publicKey string) (map[string]interface{}, error) {
	path := "v1alpha/public_key"
	jsonBody := map[string]interface{}{
		"name":       publicKeyName,
		"public_key": publicKey,
	}
	return SendPost(context, context.OmamoriAddress, path, jsonBody)
}

func GetPublicKey(context AccessContext, publicKeyUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/public_key/%s", publicKeyUuid)
	vars := map[string]interface{}{}
	return SendGet(context, context.OmamoriAddress, path, vars)
}

func ListPublicKey(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/public_key"
	vars := map[string]interface{}{}
	return SendGet(context, context.OmamoriAddress, path, vars)
}

func DeletePublicKey(context AccessContext, publicKeyUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/public_key/%s", publicKeyUuid)
	vars := map[string]interface{}{}
	return SendDelete(context, context.OmamoriAddress, path, vars)
}
