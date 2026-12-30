// Prepares the files of a release. .github/workflows/release.yml runs this.
//
//   node tools/release.ts check TAG
//   node tools/release.ts configure REPOSITORY PUBLIC_KEY OUTPUT_FILE
//   node tools/release.ts write-licenses TARGET
//   node tools/release.ts collect BUNDLE_FOLDER ARCHITECTURE OUTPUT_FOLDER
//   node tools/release.ts sign RELEASE_FOLDER
//   node tools/release.ts write-manifest RELEASE_FOLDER REPOSITORY
//   node tools/release.ts write-notes TAG REPOSITORY OUTPUT_FILE
//
// .github/workflows/offer-update.yml runs this:
//
//   node tools/release.ts offer MANIFEST FOLDER_OF_LISTS

import {execFileSync} from "node:child_process";
import * as fs from "node:fs";
import path from "node:path";
import process from "node:process";

import {javascript_packages, license_document, rust_packages} from "./lib/licenses.ts";
import {
    bundle_file_name,
    is_update,
    lists_to_update,
    read_version,
    release_config,
    release_notes,
    update_manifest,
} from "./lib/release_files.ts";

const commands: Record<string, (...arguments_: string[]) => void> = {
    check(tag) {
        const version = read_version();
        if (tag !== `v${version}`) {
            throw new Error(`The tag is ${tag}, but the version is ${version}.`);
        }
        release_notes(read_changelog(), tag);
    },

    configure(repository, public_key, output_file) {
        const config = release_config(repository, public_key);
        fs.writeFileSync(output_file, JSON.stringify(config));
    },

    "write-licenses"(target) {
        const files_with_texts = {
            "Lucide icons": "ui/settings/icons.LICENSE.txt",
            // Zulip Count, the other font, is made from it.
            "Source Sans 3": "ui/design/fonts/LICENSE.md",
        };
        const others = Object.entries(files_with_texts).map(([name, file]) => ({
            name,
            license: "",
            url: "",
            texts: [fs.readFileSync(file, "utf8").trim()],
        }));
        // The compiler adds this to each program.
        others.push({
            name: "Rust standard library",
            license: "MIT OR Apache-2.0",
            url: "https://github.com/rust-lang/rust",
            texts: [],
        });
        const packages = [...others, ...javascript_packages(), ...rust_packages(target)];
        fs.mkdirSync("dist", {recursive: true});
        fs.writeFileSync("dist/third-party-licenses.txt", license_document(packages));
    },

    collect(bundle_folder, architecture, output_folder) {
        fs.mkdirSync(output_folder, {recursive: true});
        // Each kind of bundle has its own folder.
        const files = fs.globSync("*/*", {cwd: bundle_folder});
        for (const file of files) {
            const name = bundle_file_name(path.basename(file), read_version(), architecture);
            if (name !== undefined) {
                fs.copyFileSync(path.join(bundle_folder, file), path.join(output_folder, name));
            }
        }
    },

    // The key comes from the environment.
    sign(release_folder) {
        const files = fs.readdirSync(release_folder).filter((name) => is_update(name));
        for (const file of files) {
            execFileSync(
                "pnpm",
                [
                    "tauri",
                    "signer",
                    "sign",
                    "--app-version",
                    read_version(),
                    path.join(release_folder, file),
                ],
                {stdio: "inherit"},
            );
        }
    },

    "write-manifest"(release_folder, repository) {
        const version = read_version();
        const signatures = new Map(
            fs
                .globSync("*.sig", {cwd: release_folder})
                .map((file) => [
                    path.basename(file, ".sig"),
                    fs.readFileSync(path.join(release_folder, file), "utf8"),
                ]),
        );
        const manifest = update_manifest({
            version,
            date: new Date(),
            download_url: `https://github.com/${repository}/releases/download/v${version}`,
            signatures,
        });
        fs.writeFileSync(
            path.join(release_folder, "updates.json"),
            JSON.stringify(manifest, undefined, 4),
        );
    },

    "write-notes"(tag, repository, output_file) {
        const guide = `https://github.com/${repository}/blob/${tag}/docs/installing.md`;
        const notes = release_notes(read_changelog(), tag);
        fs.writeFileSync(output_file, `[How to install the app](${guide})\n\n${notes}\n`);
    },

    offer(manifest_file, folder) {
        const version = listed_version(manifest_file);
        if (version === undefined) {
            throw new Error(`${manifest_file} is missing.`);
        }
        const file_of = (list: string): string => path.join(folder, `${list}.json`);
        const lists = lists_to_update(version, {
            stable: listed_version(file_of("stable")),
            beta: listed_version(file_of("beta")),
        });
        for (const list of lists) {
            fs.copyFileSync(manifest_file, file_of(list));
        }
    },
};

function read_changelog(): string {
    return fs.readFileSync("changelog.md", "utf8");
}

/** Reads which version a manifest names. */
function listed_version(file: string): string | undefined {
    if (!fs.existsSync(file)) {
        return undefined;
    }
    const manifest: unknown = JSON.parse(fs.readFileSync(file, "utf8"));
    if (
        typeof manifest === "object" &&
        manifest !== null &&
        "version" in manifest &&
        typeof manifest.version === "string"
    ) {
        return manifest.version;
    }
    throw new Error(`${file} names no version.`);
}

const [command = "", ...command_arguments] = process.argv.slice(2);
const run = commands[command];
if (run === undefined || command_arguments.length < run.length) {
    throw new Error("See the top of tools/release.ts for how to use it.");
}
run(...command_arguments);
