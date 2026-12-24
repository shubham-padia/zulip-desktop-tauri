// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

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
    button("Select file").click();
    expect(commands.choose_custom_css_file).toHaveBeenCalledOnce();

    open_settings("/home/maya/zulip.css");
    expect(text(".path")).toBe("/home/maya/zulip.css");
    expect(button("Change the CSS file").getAttribute("aria-describedby")).toBe(
        document.querySelector(".path")!.id,
    );
    button("Change the CSS file").click();
    expect(commands.choose_custom_css_file).toHaveBeenCalledTimes(2);

    button("Remove the CSS file").click();
    expect(commands.change_setting).toHaveBeenLastCalledWith("custom_css_file", null);
    expect(document.activeElement).toBe(button("Select file"));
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

test("the user saves the logs, and finds the file", async () => {
    open_settings();
    vi.mocked(commands.save_logs).mockResolvedValueOnce(false);
    button("Save logs").click();
    expect(text("main [role=status]")).toBe("Saving…");
    expect(is_turned_off("Save logs")).toBe(true);
    button("Save logs").click();
    expect(commands.save_logs).toHaveBeenCalledOnce();
    await vi.waitFor(() => {
        expect(text("main [role=status]")).toBe(
            "Couldn't save the logs. Check that your disk isn't full.",
        );
    });

    vi.mocked(commands.save_logs).mockResolvedValueOnce(true);
    button("Save logs").click();
    await vi.waitFor(() => {
        expect(text("main [role=status]")).toBe("Saved to your downloads folder.");
    });

    button("General").click();
    button("Advanced").click();
    expect(text("main [role=status]")).toBe("");

    vi.mocked(commands.save_logs).mockResolvedValueOnce(true);
    button("Save logs").click();
    await vi.waitFor(() => {
        button("Show in folder").click();
    });
    expect(commands.show_saved_logs).toHaveBeenCalledOnce();
    expect(button("Save logs")).toBeDefined();
});

test("the user can reset the app", () => {
    open_settings();
    button("Reset app").click();

    expect(commands.reset_app).toHaveBeenCalledOnce();
});

test("the user learns that something went wrong with the logs", async () => {
    vi.spyOn(console, "error").mockReturnValue();
    open_settings();
    vi.mocked(commands.save_logs).mockRejectedValueOnce("failed");
    button("Save logs").click();

    await vi.waitFor(() => {
        expect(text("main [role=status]")).toBe(
            "Couldn't save the logs. Check that your disk isn't full.",
        );
    });
    expect(is_turned_off("Save logs")).toBe(false);
});
