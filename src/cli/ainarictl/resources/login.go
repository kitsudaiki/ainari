// SPDX-FileCopyrightText: 2024 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_resources

import (
	ainarictl_common "ainarictl/common"
	"os"

	ainari_sdk "github.com/kitsudaiki/ainari"
)

// loginContext is the context of the login of the current command, whose session is ended after
// the command, so it doesn't stay open until its maximal lifetime.
var loginContext *ainari_sdk.AccessContext

// Login logs in with the credentials of the environment-variables and starts a new session at the
// backend, which is ended by Logout after the command.
func Login() (ainari_sdk.AccessContext, error) {

	user := os.Getenv("AINARI_USER")
	passphrase := os.Getenv("AINARI_PASSPHRASE")
	address := os.Getenv("AINARI_ADDRESS")
	// optional, the default-project of the user is used, if not set
	project := os.Getenv("AINARI_PROJECT")

	if user == "" {
		panic("AINARI_USER is not set")
	}
	if passphrase == "" {
		panic("AINARI_PASSPHRASE is not set")
	}
	if address == "" {
		panic("AINARI_ADDRESS is not set")
	}

	context, err := ainari_sdk.RequestContext(address, user, passphrase, project, ainarictl_common.DisableTlsVerification)
	if err == nil {
		loginContext = &context
	}
	return context, err
}

// Logout ends the session of the login of the current command. Errors are ignored, because the
// session also ends at its maximal lifetime, like after a logout everywhere.
func Logout() {
	if loginContext != nil {
		_ = ainari_sdk.Logout(*loginContext)
		loginContext = nil
	}
}
