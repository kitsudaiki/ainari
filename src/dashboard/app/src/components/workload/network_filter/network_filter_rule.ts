// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

import type { FilterDirection } from "@/api";

/** Include-list of a network filter, which a rule belongs to. */
export type FilterRuleType = "ip_range" | "port";

/** One entry of an include-list of the network filter of a virtual machine. */
export interface FilterRule {
    direction: FilterDirection;
    type: FilterRuleType;
    /** The entry in its canonical notation, like `10.0.0.0/24` or `22`. */
    spec: string;
}
