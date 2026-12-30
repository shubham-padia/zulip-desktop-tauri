import {expect, test} from "vitest";

import {
    bundle_file_name,
    is_update,
    lists_to_update,
    release_config,
    release_notes,
    update_manifest,
} from "./release_files.ts";

const files = [
    "Zulip_1.2.3_aarch64.app.tar.gz",
    "Zulip_1.2.3_x64.app.tar.gz",
    "Zulip_1.2.3_arm64.deb",
    "Zulip_1.2.3_amd64.deb",
    "Zulip_1.2.3_x64-setup.exe",
    "Zulip_1.2.3_x64_en-US.msi",
];

function manifest(names: string[]): ReturnType<typeof update_manifest> {
    return update_manifest({
        version: "1.2.3",
        date: new Date(0),
        download_url: "https://example.com/v1.2.3",
        signatures: new Map(names.map((name) => [name, `signature of ${name}`])),
    });
}

test("each system gets the file that is for it", () => {
    const {platforms} = manifest(files);

    expect(platforms["darwin-x86_64"]).toEqual({
        url: "https://example.com/v1.2.3/Zulip_1.2.3_x64.app.tar.gz",
        signature: "signature of Zulip_1.2.3_x64.app.tar.gz",
    });
    const urls = Object.values(platforms).map(({url}) => url);
    expect(urls).toEqual(files.map((file) => `https://example.com/v1.2.3/${file}`));
});

test("a release has to have a file for each system", () => {
    for (const missing of files) {
        expect(() => manifest(files.filter((file) => file !== missing))).toThrow("not 0");
    }
});

test("the files of a release have names that GitHub keeps", () => {
    const names = [
        "Zulip Tauri_1.2.3_x64-setup.exe",
        "Zulip Tauri_1.2.3_x64-setup.exe.sig",
        "Zulip Tauri.app.tar.gz",
        "Zulip Tauri.app",
        "Zulip Tauri-1.2.3-1.x86_64.rpm",
        "Zulip Tauri_1.2.3_amd64.AppImage",
        "bundle_dmg.sh",
    ].map((name) => bundle_file_name(name, "1.2.3", "aarch64"));

    expect(names).toEqual([
        "Zulip-Tauri_1.2.3_x64-setup.exe",
        undefined,
        "Zulip-Tauri_1.2.3_aarch64.app.tar.gz",
        undefined,
        "Zulip-Tauri-1.2.3-1.x86_64.rpm",
        undefined,
        undefined,
    ]);
});

test("every file that the updater needs is signed", () => {
    expect(files.filter((file) => !is_update(file))).toEqual([]);
    expect(is_update("Zulip_1.2.3_aarch64.dmg")).toBe(false);
});

test("the app follows its channel and refuses an old version with a new number", () => {
    expect(release_config("zulip/app", "key")).toMatchObject({
        bundle: {createUpdaterArtifacts: true},
        plugins: {
            updater: {
                endpoints: [
                    "https://github.com/zulip/app/releases/download/updates/{{channel}}.json",
                ],
                pubkey: "key",
                requireSignedVersion: true,
            },
        },
    });
});

test("a build without a key never looks for updates", () => {
    expect(release_config("zulip/app", "")).not.toHaveProperty("plugins");
});

// Publishes versions one after the other, and returns what each list names then.
function publish(...versions: string[]): {
    stable: string | undefined;
    beta: string | undefined;
} {
    const listed: ReturnType<typeof publish> = {stable: undefined, beta: undefined};
    for (const version of versions) {
        for (const list of lists_to_update(version, listed)) {
            listed[list] = version;
        }
    }
    return listed;
}

test("a stable release is offered to everyone", () => {
    expect(publish("1.2.0")).toEqual({stable: "1.2.0", beta: "1.2.0"});
    expect(publish("1.9.0", "1.10.0")).toEqual({stable: "1.10.0", beta: "1.10.0"});
    expect(publish("1.3.0-2", "1.3.0")).toEqual({stable: "1.3.0", beta: "1.3.0"});
});

test("a beta is offered only to people who chose that", () => {
    expect(publish("1.2.0", "1.3.0-1")).toEqual({stable: "1.2.0", beta: "1.3.0-1"});
    expect(publish("1.3.0-9", "1.3.0-10").beta).toBe("1.3.0-10");
});

test("an older release never replaces a newer one", () => {
    expect(publish("1.2.0", "1.3.0-1", "1.2.1")).toEqual({stable: "1.2.1", beta: "1.3.0-1"});
    expect(publish("1.2.1", "1.1.5")).toEqual({stable: "1.2.1", beta: "1.2.1"});
    expect(publish("1.3.0", "1.3.0-2")).toEqual({stable: "1.3.0", beta: "1.3.0"});
});

test("a release can be offered again after its files changed", () => {
    expect(lists_to_update("1.2.0", {stable: "1.2.0", beta: "1.2.0"})).toEqual(["stable", "beta"]);
});

test("a version with another form is refused", () => {
    expect(() => publish("1.2.0-beta")).toThrow("1.2.0-beta is not a version");
});

test("a release gets its notes from the changelog", () => {
    const changelog = `# Version history

### v1.10.0 --unreleased

- Third.

### v1.1.0 --2027-02-01

- Second.
- More.

### v1.0.0 --2027-01-01
`;

    expect(release_notes(changelog, "v1.1.0")).toBe("- Second.\n- More.");
    for (const tag of ["v1.10.0", "v1.1", "v1.0.0"]) {
        expect(() => release_notes(changelog, tag)).toThrow(`for ${tag}`);
    }
});
