// The licenses of the code that a release contains. Most of them ask for a copy
// of their text.

import {execFileSync, execSync} from "node:child_process";
import * as fs from "node:fs";
import path from "node:path";

export type Package = {
    name: string;
    /** The short name that the package gives its license. */
    license: string;
    /** Where to find the license if the package doesn't have its text. */
    url: string;
    texts: string[];
};

type CargoMetadata = {
    packages: {
        id: string;
        name: string;
        version: string;
        license: string | null;
        repository: string | null;
        manifest_path: string;
    }[];
    workspace_members: string[];
    resolve: {nodes: {id: string; deps: {pkg: string; dep_kinds: {kind: string | null}[]}[]}[]};
};

type PnpmLicenses = Record<
    string,
    {name: string; versions: string[]; paths: string[]; license: string; homepage?: string}[]
>;

const LICENSE_FILE = /^(?:copying|copyright|licen[cs]e|notice|unlicense)/iu;
// The metadata of Cargo is long.
const OPTIONS = {encoding: "utf8", maxBuffer: 256 * 1024 * 1024} as const;

/** Lists the packages in the program for one system. */
export function rust_packages(target: string): Package[] {
    // eslint-disable-next-line @typescript-eslint/no-unsafe-assignment -- Cargo keeps this format.
    const metadata: CargoMetadata = JSON.parse(
        execFileSync(
            "cargo",
            ["metadata", "--locked", "--format-version", "1", "--filter-platform", target],
            OPTIONS,
        ),
    );
    const included = included_ids(metadata);
    return metadata.packages
        .filter(({id}) => included.has(id))
        .map(({name, version, license, repository, manifest_path}) => ({
            name: `${name} ${version}`,
            license: license ?? "",
            url: repository ?? `https://crates.io/crates/${name}`,
            texts: read_texts(path.dirname(manifest_path)),
        }));
}

/** Leaves out our own packages, and those that only build or test the app. */
export function included_ids({
    workspace_members,
    resolve,
}: Pick<CargoMetadata, "workspace_members" | "resolve">): Set<string> {
    const dependencies = new Map(
        resolve.nodes.map(({id, deps}) => [
            id,
            deps
                .filter(({dep_kinds}) => dep_kinds.some(({kind}) => kind === null))
                .map(({pkg}) => pkg),
        ]),
    );
    const ids = new Set<string>();
    const add = (id: string): void => {
        if (!ids.has(id)) {
            ids.add(id);
            const next = dependencies.get(id) ?? [];
            for (const dependency of next) {
                add(dependency);
            }
        }
    };
    for (const id of workspace_members) {
        add(id);
    }
    return new Set([...ids].filter((id) => !workspace_members.includes(id)));
}

export function javascript_packages(): Package[] {
    // eslint-disable-next-line @typescript-eslint/no-unsafe-assignment -- pnpm keeps this format.
    const licenses: PnpmLicenses = JSON.parse(
        // On Windows, pnpm is a script, which only a shell can start.
        execSync("pnpm licenses list --prod --json", OPTIONS),
    );
    return Object.values(licenses)
        .flat()
        .flatMap(({name, versions, paths, license, homepage}) =>
            paths.map((folder, index) => ({
                name: `${name} ${versions[index] ?? ""}`,
                license,
                url: homepage ?? `https://www.npmjs.com/package/${name}`,
                texts: read_texts(folder),
            })),
        );
}

function read_texts(folder: string): string[] {
    return fs
        .readdirSync(folder, {withFileTypes: true})
        .filter((entry) => entry.isFile() && LICENSE_FILE.test(entry.name))
        .map((entry) => fs.readFileSync(path.join(folder, entry.name), "utf8").trim());
}

/** Writes each text once, after the names of the packages that have it. */
export function license_document(packages: Package[]): string {
    const names_by_text = new Map<string, Set<string>>();
    for (const {name, license, url, texts} of packages) {
        const texts_or_link = texts.length > 0 ? texts : [`License: ${license}\n${url}`];
        for (const text of texts_or_link) {
            const names = names_by_text.get(text) ?? new Set();
            names_by_text.set(text, names.add(name));
        }
    }
    const line = "-".repeat(72);
    const sections = Array.from(
        names_by_text,
        ([text, names]) => `${line}\n${[...names].toSorted().join("\n")}\n${line}\n\n${text}\n`,
    );
    return ["The app contains the work of others, under these licenses.\n", ...sections].join("\n");
}
