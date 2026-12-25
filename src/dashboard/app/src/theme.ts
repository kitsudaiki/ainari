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

import { ref } from "vue";

export type Theme = "dark" | "light";

// key in the localStorage, so the selected theme is kept across page reloads and logins
const THEME_KEY = "ainari_theme";

/**
 * Loads the theme, which was selected last time
 *
 * @returns {Theme} The stored theme or "dark" as default
 */
function loadTheme(): Theme {
    return localStorage.getItem(THEME_KEY) === "light" ? "light" : "dark";
}

// currently active theme
export const theme = ref<Theme>(loadTheme());

/**
 * Applies the current theme to the html-element, whose data-theme attribute selects the
 * colors in base.css
 */
export function applyTheme(): void {
    document.documentElement.dataset.theme = theme.value;
}

/**
 * Switches to another theme and stores it for the next visit
 *
 * @param newTheme - The theme to switch to
 */
export function setTheme(newTheme: Theme): void {
    theme.value = newTheme;
    localStorage.setItem(THEME_KEY, newTheme);
    applyTheme();
}
