// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {Settings} from "../../generated/Settings.ts";
import * as commands from "../commands.ts";
import {example_snapshot} from "../example_state.ts";
import {start_shell} from "../test_shell.ts";

import {show_section} from "./state.ts";

vi.mock("../commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

beforeAll(async () => {
    shell = await start_shell();
    vi.mocked(commands.list_languages).mockResolvedValue(["ar", "de", "en", "zh-Hans"]);
});

beforeEach(() => {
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
            "English",
            "العربية",
            "简体中文",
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
        expect(options("setting-language")).toContain("English");
    });
    expect(options("setting-language")).toContain("Österreichisches Deutsch");
    expect(menu("setting-language").value).toBe("de-AT");
});
