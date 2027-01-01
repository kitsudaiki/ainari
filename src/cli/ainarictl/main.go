// SPDX-FileCopyrightText: 2023 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package main

import (
	ainarictl_common "ainarictl/common"
	ainari_resources "ainarictl/resources"
	"fmt"
	"os"

	"github.com/spf13/cobra"
)

// version of the cli, which is updated by scripts/update_version.sh
var version = "0.25.0"

var rootCmd = &cobra.Command{
	Use:     "ainarictl",
	Version: version,
	// every command logs in with its own session, which is ended afterwards
	PersistentPostRun: func(cmd *cobra.Command, args []string) {
		ainari_resources.Logout()
	},
}

func init() {
	rootCmd.PersistentFlags().BoolVarP(&ainarictl_common.PrintAsJson, "json_output", "j", false, "Return output as json")
	rootCmd.PersistentFlags().BoolVar(&ainarictl_common.DisableTlsVerification, "insecure", false, "Disable the TLS-verification")

	ainari_resources.Init_Common_Commands(rootCmd)
	ainari_resources.Init_User_Commands(rootCmd)
	ainari_resources.Init_Project_Commands(rootCmd)
	ainari_resources.Init_Task_Commands(rootCmd)
	ainari_resources.Init_VirtualMachine_Commands(rootCmd)
	ainari_resources.Init_Image_Commands(rootCmd)
	ainari_resources.Init_Volume_Commands(rootCmd)
	ainari_resources.Init_Object_Commands(rootCmd)
	ainari_resources.Init_Proxy_Commands(rootCmd)
	ainari_resources.Init_Network_Commands(rootCmd)
	ainari_resources.Init_FloatingIp_Commands(rootCmd)
	ainari_resources.Init_NetworkFilter_Commands(rootCmd)
	ainari_resources.Init_Host_Commands(rootCmd)
	ainari_resources.Init_Secret_Commands(rootCmd)
	ainari_resources.Init_PublicKey_Commands(rootCmd)
	ainari_resources.Init_Quota_Commands(rootCmd)
	ainari_resources.Init_VmType_Commands(rootCmd)
	ainari_resources.Init_Log_Commands(rootCmd)
	ainari_resources.Init_Backup_Commands(rootCmd)
}

func main() {
	if err := rootCmd.Execute(); err != nil {
		fmt.Println(err)
		os.Exit(1)
	}
}
