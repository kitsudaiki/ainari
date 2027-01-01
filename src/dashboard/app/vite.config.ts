// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import { fileURLToPath, URL } from "node:url";

export default defineConfig({
  plugins: [vue()],
  root: ".",
  resolve: {
      alias: {
          "@": fileURLToPath(new URL("./src", import.meta.url)),
      },
  },
  server: {
    host: "0.0.0.0",
    port: 5173
  }
});
