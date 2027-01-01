// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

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
