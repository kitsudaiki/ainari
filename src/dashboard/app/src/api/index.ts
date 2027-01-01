// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

// Single entry-point for the api-layer. The modules are namespaced by the component
// they talk to, because the same resource-name can exist on more than one component
// (for example `host` on the hanami and on the ryokan).

export * as hanami from "./hanami";
export * as isekai from "./isekai";
export * as miko from "./miko";
export * as omamori from "./omamori";
export * as omikuji from "./omikuji";
export * as ryokan from "./ryokan";
export * as sakura from "./sakura";
export * from "./types";
export { hasIsekai } from "./client";
