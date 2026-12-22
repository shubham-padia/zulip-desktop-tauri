// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {Settings} from "../../generated/Settings.ts";
import type {Snapshot} from "../../generated/Snapshot.ts";
import * as commands from "../commands.ts";
import {example_organization, example_snapshot} from "../example_state.ts";
import {start_shell, text} from "../test_shell.ts";

vi.mock("../commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

const a = example_organization("a");

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    vi.resetAllMocks();
    shell.show(settings());
});

function settings(changes: Partial<Settings> = {}, locked: (keyof Settings)[] = []): Snapshot {
    const snapshot = example_snapshot(a);
    return {
        ...snapshot,
        view: "settings",
        settings: {settings: {...snapshot.settings.settings, ...changes}, locked},
    };
}

function theme_options(): HTMLInputElement[] {
    return [...document.querySelectorAll<HTMLInputElement>("input[name=theme]")];
}

test("the theme can be changed", () => {
    expect(theme_options().map((option) => option.checked)).toEqual([true, false, false]);

    theme_options()[2]!.click();

    expect(commands.change_setting).toHaveBeenCalledExactlyOnceWith("theme", "dark");
});

test("a change that fails is undone on the page", async () => {
    vi.spyOn(console, "error").mockReturnValue();
    vi.mocked(commands.change_setting).mockRejectedValue({not_saved: "failed"});

    theme_options()[2]!.click();

    await vi.waitFor(() => {
        expect(theme_options().map((option) => option.checked)).toEqual([true, false, false]);
    });
});

test("the choice stays while it is saved", async () => {
    vi.useFakeTimers();
    vi.mocked(commands.change_setting).mockImplementation(async () => {
        await new Promise((resolve) => {
            setTimeout(resolve, 1000);
        });
    });
    theme_options()[2]!.click();

    // An unrelated change comes before the answer.
    const snapshot = settings();
    shell.show({...snapshot, organizations: [{...a, unread_count: 1}]});
    expect(theme_options().map((option) => option.checked)).toEqual([false, false, true]);

    // Then the app decides again.
    await vi.runAllTimersAsync();
    shell.show(settings({theme: "light"}));
    expect(theme_options().map((option) => option.checked)).toEqual([false, true, false]);
    vi.useRealTimers();
});

test("a setting of the administrator can't be changed", () => {
    shell.show(settings({theme: "light"}, ["theme"]));

    expect(theme_options().map((option) => option.disabled)).toEqual([true, true, true]);
    const description = document
        .querySelector("[role=radiogroup]")!
        .getAttribute("aria-describedby")!;
    expect(description.split(" ").map((id) => text(`#${id}`))).toContain(
        "Set by your administrator",
    );
});
