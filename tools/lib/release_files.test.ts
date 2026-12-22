import {expect, test} from "vitest";

import {bundle_file_name, is_update, release_config, update_manifest} from "./release_files.ts";

const files = [
    "Zulip_1.2.3_aarch64.app.tar.gz",
    "Zulip_1.2.3_x64.app.tar.gz",
    "Zulip_1.2.3_aarch64.AppImage",
    "Zulip_1.2.3_amd64.AppImage",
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
        "bundle_dmg.sh",
    ].map((name) => bundle_file_name(name, "1.2.3", "aarch64"));

    expect(names).toEqual([
        "Zulip-Tauri_1.2.3_x64-setup.exe",
        undefined,
        "Zulip-Tauri_1.2.3_aarch64.app.tar.gz",
        undefined,
        undefined,
    ]);
});

test("every file that the updater needs is signed", () => {
    expect(files.filter((file) => !is_update(file))).toEqual([]);
    expect(is_update("Zulip_1.2.3_aarch64.dmg")).toBe(false);
    expect(is_update("Zulip_1.2.3_amd64.deb")).toBe(false);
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
