// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {Settings} from "../../generated/Settings.ts";
import * as commands from "../commands.ts";
import {example_snapshot} from "../example_state.ts";
import {get_platform} from "../platform.ts";
import {button, start_shell} from "../test_shell.ts";

import {show_section} from "./settings_state.ts";

vi.mock("../commands.ts");
vi.mock("../platform.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

beforeAll(async () => {
    shell = await start_shell();
    vi.mocked(commands.list_languages).mockResolvedValue(["ar", "de", "en", "zh-Hans"]);
});

beforeEach(() => {
    vi.mocked(get_platform).mockReturnValue("linux");
    show_section("general");
});

function show(changes: Partial<Settings>): void {
    const snapshot = example_snapshot();
    Object.assign(snapshot.settings.settings, changes);
    shell.show({...snapshot, view: "settings"});
}

function menu(id: string): HTMLSelectElement {
    return document.querySelector<HTMLSelectElement>(`#${id}`)!;
}

function options(id: string): string[] {
    return Array.from(menu(id).options, (option) => option.textContent.trim());
}

function choose(id: string, value: string): void {
    menu(id).value = value;
    menu(id).dispatchEvent(new Event("change", {bubbles: true}));
}

test("the user finds each language under its own name", async () => {
    show({language: "de"});

    await vi.waitFor(() => {
        expect(options("setting-language")).toEqual([
            "System default",
            "Deutsch",
            "English (United States)",
            "العربية",
            "中文（简体）",
        ]);
    });
    expect(menu("setting-language").value).toBe("de");

    choose("setting-language", "zh-Hans");
    expect(commands.change_setting).toHaveBeenLastCalledWith("language", "zh-Hans");
    choose("setting-language", "");
    expect(commands.change_setting).toHaveBeenLastCalledWith("language", null);
});

test("a language that the app has no translation for is still shown", async () => {
    show({language: "de-AT"});

    await vi.waitFor(() => {
        expect(options("setting-language")).toContain("English (United States)");
    });
    expect(options("setting-language")).toContain("Deutsch (Österreich)");
    expect(menu("setting-language").value).toBe("de-AT");
});

test("the user chooses up to three languages for spelling", async () => {
    vi.mocked(commands.list_spelling_languages).mockResolvedValue({
        available: ["en-US", "fr", "de", "not a code"],
        default: ["en-US"],
    });
    const id = "setting-spelling_languages";
    // The app asks each time that the settings open.
    shell.show(example_snapshot());
    show({});
    await vi.waitFor(() => {
        expect(options(id)).toEqual(["Add a language", "Deutsch", "Français", "not a code"]);
    });

    show({check_spelling: false});
    expect(menu(id).disabled).toBe(true);
    expect(button("Remove English (United States)").disabled).toBe(true);
    show({});

    choose(id, "de");
    expect(commands.change_setting).toHaveBeenLastCalledWith("spelling_languages", ["en-US", "de"]);
    menu(id).focus();
    choose(id, "fr");
    expect(menu(id)).toBeNull();
    expect(document.activeElement).toBe(button("Remove Français"));

    button("Remove Deutsch").click();
    expect(commands.change_setting).toHaveBeenLastCalledWith("spelling_languages", ["en-US", "fr"]);
    expect(options(id)).toContain("Deutsch");
    expect(document.activeElement).toBe(menu(id));
});

test.each([
    ["macos", "Uses the languages chosen in System Settings."],
    ["windows", "Uses the languages chosen in Windows Settings."],
] as const)("%s has the languages for spelling in its own settings", async (system, hint) => {
    vi.mocked(get_platform).mockReturnValue(system);
    vi.mocked(commands.list_spelling_languages).mockResolvedValue({available: [], default: []});
    shell.show(example_snapshot());
    show({});

    await vi.waitFor(() => {
        expect(menu("setting-spelling_languages")).toBeNull();
    });
    expect(document.querySelector("#setting-check_spelling-hint")?.textContent).toBe(hint);
});
