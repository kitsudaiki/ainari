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

var getProxyCmd = &cobra.Command{
	Use:   "get PROXY_UUID",
	Short: "Get information of a specific proxy.",
	Args:  cobra.ExactArgs(1),
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		proxyUuid := args[0]
		content, err := ainari_sdk.GetProxy(context, proxyUuid)
		if err == nil {
			ainarictl_common.PrintSingle(content)
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var listProxyCmd = &cobra.Command{
	Use:   "list",
	Short: "List all proxy.",
	Run: func(cmd *cobra.Command, args []string) {
		context, err := Login()
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		content, err := ainari_sdk.ListProxy(context)
		if err == nil {
			ainarictl_common.PrintList(content["proxys"].([]interface{}))
		} else {
			fmt.Println(err)
			os.Exit(1)
		}
	},
}

var proxyCmd = &cobra.Command{
	Use:   "proxy",
	Short: "Show the proxies, which make the virtual machines reachable. They are managed by the virtual machines.",
}

func Init_Proxy_Commands(rootCmd *cobra.Command) {
	rootCmd.AddCommand(proxyCmd)

	proxyCmd.AddCommand(getProxyCmd)
	proxyCmd.AddCommand(listProxyCmd)
}
