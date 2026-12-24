// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {Snapshot} from "../../generated/Snapshot.ts";
import type {UpdateStatus} from "../../generated/UpdateStatus.ts";
import * as commands from "../commands.ts";
import {example_snapshot} from "../example_state.ts";
import {button, is_turned_off, start_shell, text} from "../test_shell.ts";

import {show_section} from "./settings_state.ts";

vi.mock("../commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    vi.resetAllMocks();
    show_section("updates");
});

function show(update: UpdateStatus, changes: Partial<Snapshot> = {}): void {
    shell.show({...example_snapshot(), ...changes, view: "settings", update});
}

test.each<[UpdateStatus, string]>([
    [{kind: "idle"}, ""],
    [{kind: "checking"}, "Checking for updates…"],
    [{kind: "up_to_date"}, "Zulip is up to date."],
    [
        {kind: "failed", is_offline: true},
        "Couldn't check for updates. Check your internet connection, then try again.",
    ],
    [{kind: "failed", is_offline: false}, "Couldn't check for updates."],
    [{kind: "available", version: "6.1.0"}, "Zulip 6.1.0 is available."],
    [{kind: "downloading", version: "6.1.0"}, "Downloading Zulip 6.1.0…"],
    [
        {kind: "download_failed", version: "6.1.0", is_offline: true},
        "Couldn't download Zulip 6.1.0. Check your internet connection, then try again.",
    ],
    [
        {kind: "download_failed", version: "6.1.0", is_offline: false},
        "Couldn't download Zulip 6.1.0.",
    ],
    [{kind: "ready", version: "6.1.0"}, "Zulip 6.1.0 is ready to install."],
])("the page follows an update: %j", (update, status) => {
    show(update);

    expect(text("main .label")).toBe("Zulip 6.0.0");
    expect(text("main [role=status]")).toBe(status);
});

test("the user can look for updates, but not twice at once", () => {
    show({kind: "idle"});
    button("Check for updates").click();
    expect(commands.check_for_updates).toHaveBeenCalledOnce();

    show({kind: "checking"});
    expect(is_turned_off("Check for updates")).toBe(true);
    button("Check for updates").click();
    expect(commands.check_for_updates).toHaveBeenCalledOnce();
});

test("an update is not downloaded twice at once", () => {
    show({kind: "downloading", version: "6.1.0"});

    expect(is_turned_off("Check for updates")).toBe(true);
    button("Check for updates").click();
    expect(commands.check_for_updates).not.toHaveBeenCalled();
});

test("the button keeps the focus while an update goes on", () => {
    show({kind: "available", version: "6.1.0"});
    const download = button("Download");
    download.focus();

    show({kind: "downloading", version: "6.1.0"});
    expect(document.activeElement).toBe(download);
    show({kind: "ready", version: "6.1.0"});

    expect(document.activeElement).toBe(download);
    expect(button("Install and relaunch")).toBe(download);
});

test.each<[string, UpdateStatus]>([
    ["Download", {kind: "available", version: "6.1.0"}],
    ["Try again", {kind: "download_failed", version: "6.1.0", is_offline: true}],
])("the button %s downloads an update", (name, update) => {
    show(update);
    button(name).click();

    expect(commands.download_update).toHaveBeenCalledOnce();
    expect(commands.check_for_updates).not.toHaveBeenCalled();
});

test("an update can be installed", () => {
    show({kind: "ready", version: "6.1.0"});
    button("Install and relaunch").click();

    expect(commands.restart_to_update).toHaveBeenCalledOnce();
});

test("beta versions need the updates to be on", () => {
    const snapshot = example_snapshot();
    snapshot.settings.settings.update_automatically = false;
    snapshot.settings.settings.install_beta_updates = true;
    show({kind: "idle"}, snapshot);

    const beta = document.querySelector<HTMLInputElement>("#setting-install_beta_updates")!;
    expect(beta.disabled).toBe(true);
    expect(beta.checked).toBe(false);
});

test("beta versions stay off after the user turned the updates off", async () => {
    const snapshot = example_snapshot();
    show({kind: "idle"}, snapshot);
    const updates = document.querySelector<HTMLInputElement>("#setting-update_automatically")!;
    updates.click();
    expect(commands.change_settings).toHaveBeenCalledExactlyOnceWith({
        update_automatically: false,
        install_beta_updates: false,
    });

    await vi.waitFor(() => {
        expect(updates.checked).toBe(true);
    });

    // The app refuses a change to a setting of an administrator.
    snapshot.settings.locked = ["install_beta_updates"];
    show({kind: "idle"}, snapshot);
    updates.click();
    expect(commands.change_setting).toHaveBeenCalledExactlyOnceWith("update_automatically", false);
});

test("a package manager updates some copies of the app", () => {
    show({kind: "idle"}, {updated_by_package_manager: true});

    expect(text("main [role=status]")).toBe("Your package manager updates Zulip.");
    expect(text("main")).toContain("Tell me about new versions");

    show({kind: "available", version: "6.1.0"}, {updated_by_package_manager: true});
    expect(text("main [role=status]")).toBe(
        "Zulip 6.1.0 is available. Update it with your package manager.",
    );
    expect(button("Check for updates")).toBeDefined();
});

test("a copy that can't update has only its version", () => {
    show({kind: "unavailable"});

    expect(text("main")).toBe("Zulip 6.0.0");
});
