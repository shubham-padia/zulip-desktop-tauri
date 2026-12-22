// @vitest-environment jsdom
import {beforeEach, expect, test, vi} from "vitest";

import type {Snapshot} from "../generated/Snapshot.ts";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import {initialize} from "./shell.ts";

vi.mock("./commands.ts");

let on_resize: () => void;
let render: (snapshot: Snapshot) => void;

beforeEach(async () => {
    // jsdom doesn't lay out pages.
    vi.stubGlobal(
        "ResizeObserver",
        class {
            observe = vi.fn();

            constructor(callback: () => void) {
                on_resize = callback;
            }
        },
    );
    document.body.innerHTML = '<nav id="organizations"></nav><main id="page"></main>';
    await initialize();
    [render] = vi.mocked(commands.subscribe).mock.lastCall!;
    render(example_snapshot(example_organization("a"), example_organization("b")));
});

test("the active organization is marked", () => {
    const buttons = [...document.querySelectorAll("button")];

    expect(buttons.map((button) => button.textContent)).toEqual(["a", "b"]);
    expect(buttons.map((button) => button.ariaCurrent)).toEqual(["true", null]);
});

test("the focus stays where it is when something changes", () => {
    const button = document.querySelectorAll("button")[1]!;
    button.focus();

    render(example_snapshot(example_organization("c"), example_organization("b")));

    expect(document.querySelector("#organizations")!.textContent).toBe("cb");
    expect(document.activeElement).toBe(button);
});

test("a click activates an organization", () => {
    document.querySelectorAll("button")[1]!.click();

    expect(commands.activate_organization).toHaveBeenCalledExactlyOnceWith("id-of-b");
});

test("the page of an organization covers its place in the window", () => {
    const page = document.querySelector("#page")!;
    page.getBoundingClientRect = () =>
        new DOMRect(60, 30, window.innerWidth - 60, window.innerHeight - 30);

    on_resize();

    expect(commands.place_page).toHaveBeenCalledExactlyOnceWith({
        top: 30,
        right: 0,
        bottom: 0,
        left: 60,
    });
});
