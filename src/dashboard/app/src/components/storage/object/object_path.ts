// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

// Paths of the object store, like they are checked by `core/object_path.rs` of the ryokan.

/** Maximum length of a name in bytes */
const MAX_NAME_LENGTH = 255;

/**
 * Checks the name of a file or directory.
 *
 * @param name - The name
 *
 * @returns A description of the problem, or null for a valid name
 */
export function nameError(name: string): string | null {
    const length = new TextEncoder().encode(name).length;
    if (length === 0 || length > MAX_NAME_LENGTH) {
        return `The name must have 1 to ${MAX_NAME_LENGTH} bytes`;
    }
    if (name === "." || name === "..") {
        return "The names '.' and '..' are not allowed";
    }
    // eslint-disable-next-line no-control-regex
    if (/[/\u0000-\u001f\u007f]/.test(name)) {
        return "The name must not contain '/' or control characters";
    }
    return null;
}

/**
 * Returns the path of an entry within a directory.
 *
 * @param parent - Path of the directory
 * @param name - Name or relative path of the entry
 *
 * @returns The absolute path of the entry
 */
export function childPath(parent: string, name: string): string {
    return parent === "/" ? `/${name}` : `${parent}/${name}`;
}

/**
 * Returns the path of the parent-directory.
 *
 * @param path - Absolute path of an entry
 *
 * @returns The path of its directory, `/` for the entries in the root
 */
export function parentPath(path: string): string {
    const index = path.lastIndexOf("/");
    return index <= 0 ? "/" : path.substring(0, index);
}

/**
 * Splits a path into the paths of all its directories for a breadcrumb.
 *
 * @param path - Absolute path of a directory
 *
 * @returns The name and the path of the root and of every segment
 */
export function breadcrumb(path: string): { name: string; path: string }[] {
    const crumbs = [{ name: "/", path: "/" }];
    let current = "/";
    for (const segment of path.split("/").filter((s) => s.length > 0)) {
        current = childPath(current, segment);
        crumbs.push({ name: segment, path: current });
    }
    return crumbs;
}
