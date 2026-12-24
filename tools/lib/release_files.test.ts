import {expect, test} from "vitest";

import {
    bundle_file_name,
    is_update,
    lists_to_update,
    release_config,
    update_manifest,
    updater_key_id,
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

test("a signature belongs to one key", () => {
    // Made with `pnpm tauri signer`, for this test.
    const public_key =
        "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEIxM0E5QTI5QTM4QkRDNjYKUldSbTNJdWpLWm82c2F1V1kzdWhUU0lqZjR6U2ZjTEg5djh4dGZURUIxcjBSNk5xYkFTOEh1ZkEK";
    const signature =
        "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSbTNJdWpLWm82c1JFQkY4WkFydEZyZGp0ejdMWXAyN3RVWHM3RG0zLzIzaGRQL3pqbm5LbHJBUDZLdWlUSXhHdTZ5cUgzYWx5WlpxVWd4VzJGcm14d0R0STNPek56RlFZPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4MDc3MzA2CWZpbGU6Zi56aXAJdmVyc2lvbjoxLjAuMAp6RkdPZXdhenJXVFJYc2RObWlxc2FzSGpVMW5UbWlvdXlSOVVQZDZXOEF3YmFaN21pbENmckc0dytsTCsySFI0UWVteWpoalA2TVhMMWpWekJHZ0JEQT09Cg==";
    const other_key = Buffer.from(`untrusted comment\n${btoa("Ed another key")}`);

    expect(updater_key_id(signature)).toBe(updater_key_id(public_key));
    expect(updater_key_id(other_key.toString("base64"))).not.toBe(updater_key_id(public_key));
    expect(() => updater_key_id("")).toThrow("neither a key nor a signature");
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
