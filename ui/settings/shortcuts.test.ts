// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import {example_snapshot} from "../example_state.ts";
import {get_platform} from "../platform.ts";
import {start_shell} from "../test_shell.ts";

import {show_section} from "./settings_state.ts";

vi.mock("../commands.ts");
vi.mock("../platform.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    show_section("shortcuts");
});

function keys(name: string): string[] {
    const row = [...document.querySelectorAll("tr")].find(
        (each) => each.querySelector("th")!.textContent === name,
    )!;
    return [...row.querySelectorAll("kbd")].map((key) => key.textContent);
}

test.each([
    {system: "macos", settings: ["⌘", ","], back: ["⌘", "←"], full_screen: ["⌃", "⌘", "F"]},
    {system: "windows", settings: ["Ctrl", ","], back: ["Alt", "←"], full_screen: ["F11"]},
    {system: "linux", settings: ["Ctrl", ","], back: ["Alt", "←"], full_screen: ["F11"]},
] as const)("the shortcuts are those of $system", ({system, settings, back, full_screen}) => {
    vi.mocked(get_platform).mockReturnValue(system);
    shell.show({...example_snapshot(), view: "settings"});

    expect(keys("App settings")).toEqual(settings);
    expect(keys("Go back")).toEqual(back);
    expect(keys("Full screen")).toEqual(full_screen);
    expect(keys("Move between the organizations and the page")).toEqual(["F6"]);
});
