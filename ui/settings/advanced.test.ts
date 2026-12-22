// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import * as commands from "../commands.ts";
import {example_snapshot} from "../example_state.ts";
import {button, start_shell, text} from "../test_shell.ts";

import {show_section} from "./state.ts";

vi.mock("../commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    vi.resetAllMocks();
    show_section("advanced");
    // This closes the settings.
    shell.show(example_snapshot());
});

function open_settings(custom_css_file: string | null = null): void {
    const snapshot = example_snapshot();
    snapshot.settings.settings.custom_css_file = custom_css_file;
    shell.show({...snapshot, view: "settings"});
}

test("the user chooses, changes and removes a CSS file", () => {
    vi.mocked(commands.is_custom_css_file_missing).mockResolvedValue(false);
    open_settings();
    expect(text(".path")).toBe("No file");
    button("Choose file").click();
    expect(commands.choose_custom_css_file).toHaveBeenCalledOnce();

    open_settings("/home/maya/zulip.css");
    expect(text(".path")).toBe("/home/maya/zulip.css");
    button("Change the CSS file").click();
    expect(commands.choose_custom_css_file).toHaveBeenCalledTimes(2);

    button("Remove the CSS file").click();
    expect(commands.change_setting).toHaveBeenLastCalledWith("custom_css_file", null);
    expect(document.activeElement).toBe(button("Choose file"));
});

test("the user learns that the CSS file can't be read", async () => {
    vi.mocked(commands.is_custom_css_file_missing).mockResolvedValue(true);
    open_settings("/disk/zulip.css");

    await vi.waitFor(() => {
        expect(text("main .field-error")).toBe(
            "Zulip can't read this file, so its styles aren't applied.",
        );
    });
});

test("a CSS file that is back is found when the user chooses it again", async () => {
    vi.mocked(commands.is_custom_css_file_missing).mockResolvedValue(true);
    open_settings("/disk/zulip.css");
    await vi.waitFor(() => {
        expect(document.querySelector("main .field-error")).not.toBeNull();
    });

    // The setting stays the same, so the app sends no new state.
    vi.mocked(commands.is_custom_css_file_missing).mockResolvedValue(false);
    button("Change the CSS file").click();

    await vi.waitFor(() => {
        expect(document.querySelector("main .field-error")).toBeNull();
    });
});
