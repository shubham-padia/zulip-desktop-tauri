// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {Snapshot} from "../../generated/Snapshot.ts";
import * as commands from "../commands.ts";
import {example_snapshot} from "../example_state.ts";
import {button, start_shell, text} from "../test_shell.ts";

import {show_section} from "./settings_state.ts";

vi.mock("../commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    vi.resetAllMocks();
    show_section("files");
    // This closes the settings.
    shell.show(example_snapshot());
});

function open_settings(downloads_folder: string | null = null): Snapshot {
    const snapshot: Snapshot = {...example_snapshot(), view: "settings"};
    snapshot.settings.settings.downloads_folder = downloads_folder;
    shell.show(snapshot);
    return snapshot;
}

test("the user sees and changes where downloads go", async () => {
    vi.mocked(commands.find_downloads_folder).mockResolvedValue({
        path: "/home/maya/Downloads",
        is_missing: false,
    });
    open_settings();
    await vi.waitFor(() => {
        expect(text(".path")).toBe("/home/maya/Downloads");
    });
    expect(document.querySelector("main .field-error")).toBeNull();
    // A screen reader says the folder with the button.
    expect(button("Change the downloads folder").getAttribute("aria-describedby")).toBe(
        document.querySelector(".path")!.id,
    );

    button("Change the downloads folder").click();
    expect(commands.choose_downloads_folder).toHaveBeenCalledOnce();

    vi.mocked(commands.find_downloads_folder).mockResolvedValue({
        path: "/files",
        is_missing: false,
    });
    open_settings("/files");
    await vi.waitFor(() => {
        expect(text(".path")).toBe("/files");
    });
});

test("a folder that is back is found when the user chooses it again", async () => {
    vi.mocked(commands.find_downloads_folder).mockResolvedValue({path: "/disk", is_missing: true});
    open_settings("/disk");
    await vi.waitFor(() => {
        expect(document.querySelector("main .field-error")).not.toBeNull();
    });

    // The setting stays the same, so the app sends no new state.
    vi.mocked(commands.find_downloads_folder).mockResolvedValue({path: "/disk", is_missing: false});
    button("Change the downloads folder").click();

    await vi.waitFor(() => {
        expect(document.querySelector("main .field-error")).toBeNull();
    });
});

test("the user learns that the folder is gone when the settings open again", async () => {
    vi.mocked(commands.find_downloads_folder).mockResolvedValue({path: "/disk", is_missing: false});
    open_settings("/disk");
    await vi.waitFor(() => {
        expect(text(".path")).toBe("/disk");
    });
    // An unrelated change doesn't ask again.
    open_settings("/disk");
    expect(commands.find_downloads_folder).toHaveBeenCalledOnce();

    vi.mocked(commands.find_downloads_folder).mockResolvedValue({path: "/disk", is_missing: true});
    shell.show(example_snapshot());
    open_settings("/disk");

    await vi.waitFor(() => {
        expect(text("main .field-error")).toBe(
            "Zulip can't save to this folder. Files are saved to your downloads folder until you choose another.",
        );
    });
});

test("nobody is asked to choose another folder than the administrator's", async () => {
    vi.mocked(commands.find_downloads_folder).mockResolvedValue({path: "/disk", is_missing: true});
    const snapshot = open_settings("/disk");
    snapshot.settings.locked = ["downloads_folder"];
    shell.show(snapshot);

    await vi.waitFor(() => {
        expect(text("main .field-error")).toBe(
            "Zulip can't save to this folder, so files are saved to your downloads folder.",
        );
    });
});

test("an administrator can choose the folder", () => {
    const snapshot = open_settings("/files");
    snapshot.settings.locked = ["downloads_folder"];
    shell.show(snapshot);

    expect(button("Change the downloads folder").disabled).toBe(true);
    expect(text("#setting-downloads_folder-lock")).toBe("Set by your administrator");
});
