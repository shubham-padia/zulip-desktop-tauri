import * as fs from "node:fs";

// The updater looks for these names. They come from the operating system, the
// processor and, for the second kind of installer on Windows, the installer.
//
// The app never installs a package for Linux. It only tells the user that there is
// a new version, but the updater needs a file to find that out. The app from the
// .rpm also finds the .deb here.
const UPDATE_FILES = {
    "darwin-aarch64": /_aarch64\.app\.tar\.gz$/,
    "darwin-x86_64": /_x64\.app\.tar\.gz$/,
    "linux-aarch64": /_arm64\.deb$/,
    "linux-x86_64": /_amd64\.deb$/,
    "windows-x86_64": /_x64-setup\.exe$/,
    "windows-x86_64-msi": /_x64_en-US\.msi$/,
};

type UpdateManifest = {
    version: string;
    pub_date: string;
    platforms: Record<string, {url: string; signature: string}>;
};

/** Reads the version, which has to be the same everywhere. */
export function read_version(): string {
    const root = new URL("../../", import.meta.url);
    const cargo = fs.readFileSync(new URL("Cargo.toml", root), "utf8");
    const version = /^version = "(?<version>.+)"$/m.exec(cargo)?.groups?.["version"];
    const package_json = fs.readFileSync(new URL("package.json", root), "utf8");
    if (version === undefined || !package_json.includes(`"version": "${version}"`)) {
        throw new Error("Cargo.toml and package.json have different versions.");
    }
    return version;
}

/** Whether the updater needs a file, which has to be signed then. */
export function is_update(name: string): boolean {
    return Object.values(UPDATE_FILES).some((pattern) => pattern.test(name));
}

const resources = {
    // The keys are relative to src-tauri.
    "../LICENSE": "LICENSE.txt",
    "../dist/third-party-licenses.txt": "third-party-licenses.txt",
};

/**
 * Returns what a release adds to tauri.conf.json: the texts of the licenses, and
 * what the app needs to update itself.
 */
export function release_config(repository: string, public_key: string): object {
    if (public_key === "") {
        return {bundle: {resources}};
    }
    return {
        bundle: {createUpdaterArtifacts: true, resources},
        plugins: {
            updater: {
                endpoints: [
                    `https://github.com/${repository}/releases/download/updates/{{channel}}.json`,
                ],
                pubkey: public_key,
                // Otherwise, whoever controls the address could offer an old
                // version, with its known problems, as a new one.
                requireSignedVersion: true,
            },
        },
    };
}

/**
 * Returns the name of a bundle in a release, or undefined if it isn't a part of
 * one. GitHub changes spaces in names, and Tauri leaves the version and the
 * architecture out of one of them.
 */
export function bundle_file_name(
    name: string,
    version: string,
    architecture: string,
): string | undefined {
    if (!/\.(?:app\.tar\.gz|deb|dmg|exe|msi|rpm)$/.test(name)) {
        return undefined;
    }
    return name
        .replace(".app.tar.gz", () => `_${version}_${architecture}.app.tar.gz`)
        .replaceAll(" ", "-");
}

/** Returns what the changelog says about a version. */
export function release_notes(changelog: string, tag: string): string {
    const sections = changelog.split(/^### /m);
    const section = sections.find((text) => text.startsWith(`${tag} --`)) ?? "";
    const [heading = "", ...lines] = section.split("\n");
    const notes = lines.join("\n").trim();
    if (!/ --\d{4}-\d{2}-\d{2}$/.test(heading) || notes === "") {
        throw new Error(`changelog.md has no date or no notes for ${tag}.`);
    }
    return notes;
}

/** Describes a release to the copies of the app that can update to it. */
export function update_manifest(release: {
    version: string;
    date: Date;
    download_url: string;
    /** By the name of the file that each one is for. */
    signatures: Map<string, string>;
}): UpdateManifest {
    const platforms = Object.entries(UPDATE_FILES).map(([platform, pattern]) => {
        const files = [...release.signatures].filter(([name]) => pattern.test(name));
        if (files.length !== 1) {
            throw new Error(`Expected one signed file for ${platform}, not ${files.length}.`);
        }
        const [name, signature] = files[0]!;
        return [platform, {url: `${release.download_url}/${name}`, signature}] as const;
    });
    return {
        version: release.version,
        pub_date: release.date.toISOString(),
        platforms: Object.fromEntries(platforms),
    };
}

/**
 * Returns the lists that should name a release from now on.
 *
 * Someone can publish a fix for an old version after a newer one, or forget to
 * mark a beta on GitHub. Neither may change what other people are offered.
 */
export function lists_to_update(
    version: string,
    listed_versions: {stable: string | undefined; beta: string | undefined},
): ("stable" | "beta")[] {
    const is_newest_in = (listed_version: string | undefined): boolean =>
        listed_version === undefined || compare_versions(version, listed_version) >= 0;
    const lists: ("stable" | "beta")[] = [];
    if (parse_version(version).beta === Infinity && is_newest_in(listed_versions.stable)) {
        lists.push("stable");
    }
    if (is_newest_in(listed_versions.beta)) {
        lists.push("beta");
    }
    return lists;
}

/** A beta comes before the version that it leads to. */
function parse_version(version: string): {numbers: number[]; beta: number} {
    const match = /^(\d+)\.(\d+)\.(\d+)(?:-(\d+))?$/.exec(version);
    if (match === null) {
        throw new Error(`${version} is not a version such as 1.2.0 or 1.2.0-1.`);
    }
    const [, major, minor, patch, beta] = match;
    return {
        numbers: [Number(major), Number(minor), Number(patch)],
        beta: beta === undefined ? Infinity : Number(beta),
    };
}

function compare_versions(left: string, right: string): number {
    const [a, b] = [parse_version(left), parse_version(right)];
    const parts = a.numbers.map((number, index) => number - b.numbers[index]!);
    // Infinity minus itself is not a number.
    const beta = a.beta === b.beta ? 0 : a.beta - b.beta;
    return [...parts, beta].find((difference) => difference !== 0) ?? 0;
}
