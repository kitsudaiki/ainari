// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_sdk

func GetVersion(context AccessContext, address string) (map[string]interface{}, error) {
	path := "v1alpha/version"
	vars := map[string]interface{}{}
	return SendGet(context, address, path, vars)
}
