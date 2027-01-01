// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

import (
	"fmt"
)

// CreateNetwork creates a new network with the given name for the given subnet in CIDR-notation.
// CreateNetwork creates a new network with the given name for the given subnet in CIDR-notation.
// The traffic between the virtual machines of the network on different hosts is encrypted, unless
// disableEncryption is set.
func CreateNetwork(context AccessContext, name, subnet string, disableEncryption bool) (map[string]interface{}, error) {
	path := "v1alpha/network"
	jsonBody := map[string]interface{}{
		"name":               name,
		"subnet":             subnet,
		"disable_encryption": disableEncryption,
	}
	return SendPost(context, context.HanamiAddress, path, jsonBody)
}

func GetNetwork(context AccessContext, networkUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/network/%s", networkUuid)
	vars := map[string]interface{}{}
	return SendGet(context, context.HanamiAddress, path, vars)
}

func ListNetwork(context AccessContext) (map[string]interface{}, error) {
	path := "v1alpha/network"
	vars := map[string]interface{}{}
	return SendGet(context, context.HanamiAddress, path, vars)
}

func DeleteNetwork(context AccessContext, networkUuid string) (map[string]interface{}, error) {
	path := fmt.Sprintf("v1alpha/network/%s", networkUuid)
	vars := map[string]interface{}{}
	return SendDelete(context, context.HanamiAddress, path, vars)
}
