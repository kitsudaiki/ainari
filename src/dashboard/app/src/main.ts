// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

import { createApp } from "vue";
import App from "@/App.vue";
import { loadConfig } from "@/config";
import { applyTheme } from "@/theme";

// Fonts are bundled with the dashboard, so it doesn't depend on any external font-server
import "@fontsource/barlow/400.css";
import "@fontsource/barlow/500.css";
import "@fontsource/barlow/600.css";
import "@fontsource/barlow-semi-condensed/400.css";
import "@fontsource/barlow-semi-condensed/500.css";

// icon-font, used for example by the sidebar
import "primeicons/primeicons.css";

async function bootstrap() {
    // applied before the config is loaded, so the page doesn't flash in the other theme
    applyTheme();
    await loadConfig();

    createApp(App).mount("#app");
}

bootstrap();
