// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import {start_shell} from "./test_shell.ts";

vi.mock("./commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

const a = example_organization("a");

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    shell.show(example_snapshot(a));
    vi.clearAllMocks();
});

test("the page of an organization covers its place in the window", () => {
    document.querySelector(".web-area")!.getBoundingClientRect = () =>
        new DOMRect(60, 30, window.innerWidth - 60, window.innerHeight - 30);

    shell.resize();

    expect(commands.place_page).toHaveBeenCalledExactlyOnceWith({
        top: 30,
        right: 0,
        bottom: 0,
        left: 60,
    });
});

test("the theme is the one that the user chose", () => {
    const snapshot = example_snapshot(a);
    const {settings} = snapshot.settings;
    const with_theme = (theme: typeof settings.theme): typeof snapshot => ({
        ...snapshot,
        settings: {settings: {...settings, theme}, locked: []},
    });

    shell.show(with_theme("dark"));
    expect(document.documentElement.dataset["theme"]).toBe("dark");

    shell.show(with_theme("automatic"));
    expect(document.documentElement.dataset["theme"]).toBeUndefined();
});
