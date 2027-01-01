# SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0

"""
Small test-framework for the end-to-end tests of the local setup.

    config      settings of the setup, which can be overwritten by environment-variables
    framework   suites, tests, the shared context, the cleanup-registry and the runner
    checks      assertions, which produce readable error-messages
    waiting     polling of states, which the backend reaches asynchronously
    ssh         ssh-key-pair and commands within the virtual machines
    suites      the tests of the setup, grouped by topic
"""

import os
import sys

# the sdk is used from the source-tree, so the tests always run against the current version
REPO_DIR = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_DIR, "src", "sdk", "python", "ainari_sdk"))
