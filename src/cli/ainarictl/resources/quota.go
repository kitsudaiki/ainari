// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

package ainari_resources

import (
	ainarictl_common "ainarictl/common"
	"fmt"
	"os"

	ainari_sdk "github.com/kitsudaiki/ainari"

	"github.com/spf13/cobra"
)

var (
	maxVirtualMachine int
	maxImage          int
	maxSecret         int
	maxNetwork        int
	maxFloatingIp     int
	maxVolume         int
	maxVolumeSize     int
	maxObject         int
	maxObjectSize     int
)

var setQuotaCmd = &cobra.Command{
	Use:   "set PROJECT_ID",
	Short: "Set new quota for a project.",
	Args:  cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		projectId := args[0]

		content, err := ainari_sdk.SetQuota(context, projectId, maxVirtualMachine, maxImage, maxSecret, maxNetwork, maxFloatingIp, maxVolume, maxVolumeSize, maxObject, maxObjectSize)
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		ainarictl_common.PrintSingle(content)
	},
}

var getQuotaCmd = &cobra.Command{
	Use:   "get PROJECT_ID",
	Short: "Get the quota of a specific project.",
	Args:  cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		projectId := args[0]
		content, err := ainari_sdk.GetQuota(context, projectId)
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		ainarictl_common.PrintSingle(content)
	},
}

var listQuotaCmd = &cobra.Command{
	Use:   "list",
	Short: "List all quota.",
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		content, err := ainari_sdk.ListQuota(context)
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		ainarictl_common.PrintList(content["quotas"].([]interface{}))
	},
}

var getOwnQuotaCmd = &cobra.Command{
	Use:   "show",
	Short: "Get the quota of the project of the current login.",
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		content, err := ainari_sdk.GetOwnQuota(context)
		if err == nil {
			ainarictl_common.PrintSingle(content)
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var quotaCmd = &cobra.Command{
	Use:   "quota",
	Short: "Manage quota.",
}

func Init_Quota_Commands(rootCmd *cobra.Command) {
	rootCmd.AddCommand(quotaCmd)

	quotaCmd.AddCommand(setQuotaCmd)
	setQuotaCmd.Flags().IntVar(&maxVirtualMachine, "max_virtual_machine", 0, "Set quota as admin")
	setQuotaCmd.Flags().IntVar(&maxImage, "max_image", 0, "Set quota as admin")
	setQuotaCmd.Flags().IntVar(&maxSecret, "max_secret", 0, "Set quota as admin")
	setQuotaCmd.Flags().IntVar(&maxNetwork, "max_network", 0, "Set quota as admin")
	setQuotaCmd.Flags().IntVar(&maxFloatingIp, "max_floating_ip", 0, "Set quota as admin")
	setQuotaCmd.Flags().IntVar(&maxVolume, "max_volume", 0, "Set quota as admin")
	setQuotaCmd.Flags().IntVar(&maxVolumeSize, "max_volume_size", 0, "Set quota of the size of all volumes in GiB as admin")
	setQuotaCmd.Flags().IntVar(&maxObject, "max_object", 0, "Set quota of the number of files and directories as admin")
	setQuotaCmd.Flags().IntVar(&maxObjectSize, "max_object_size", 0, "Set quota of the size of all files in GiB as admin")

	quotaCmd.AddCommand(getQuotaCmd)

	quotaCmd.AddCommand(listQuotaCmd)

	quotaCmd.AddCommand(getOwnQuotaCmd)
}
