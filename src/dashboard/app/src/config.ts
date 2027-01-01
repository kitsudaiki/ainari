// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

export type AppConfig = {
    apiUrl: string;
};

// Private configuration storage
let config: AppConfig | null = null;

/**
 * Loads the application configuration from config.json
 *
 * @throws {Error} If the configuration file cannot be loaded
 */
export async function loadConfig(): Promise<void> {
    try {
        const response = await fetch("/config.json", { cache: "no-store" });
        if (!response.ok) {
            throw new Error(
                `Failed to load configuration: ${response.statusText}`,
            );
        }
        config = await response.json();
    } catch (error) {
        console.error("Error loading configuration:", error);
        throw error; // Re-throw to allow caller to handle
    }
}

/**
 * Retrieves the current application configuration
 *
 * @returns {AppConfig} The loaded configuration
 *
 * @throws {Error} If the configuration hasn't been loaded yet
 */
export function getConfig(): AppConfig {
    if (config === null) {
        throw new Error(
            "Configuration not loaded. Please call loadConfig() first.",
        );
    }
    return config;
}
