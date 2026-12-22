// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import {button, start_shell, text} from "./test_shell.ts";

vi.mock("./commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    shell.show(example_snapshot(example_organization("a"), example_organization("b")));
    vi.clearAllMocks();
});

test("the active organization is marked", () => {
    const buttons = [...document.querySelectorAll("button")];

    expect(buttons.map((button) => button.textContent)).toEqual(["a", "b"]);
    expect(buttons.map((button) => button.ariaCurrent)).toEqual(["true", null]);
});

test("the focus stays where it is when something changes", () => {
    button("b").focus();

    shell.show(example_snapshot(example_organization("c"), example_organization("b")));

    expect(text("#organizations")).toBe("cb");
    expect(document.activeElement).toBe(button("b"));
});

test("a click activates an organization", () => {
    button("b").click();

    expect(commands.activate_organization).toHaveBeenCalledExactlyOnceWith("id-of-b");
});

test("the page of an organization covers its place in the window", () => {
    const page = document.querySelector("#page")!;
    page.getBoundingClientRect = () =>
        new DOMRect(60, 30, window.innerWidth - 60, window.innerHeight - 30);

    shell.resize();

    expect(commands.place_page).toHaveBeenCalledExactlyOnceWith({
        top: 30,
        right: 0,
        bottom: 0,
        left: 60,
    });
});
