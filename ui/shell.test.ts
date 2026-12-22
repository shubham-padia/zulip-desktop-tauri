// @vitest-environment jsdom
import {beforeEach, expect, test, vi} from "vitest";

import type {Snapshot} from "../generated/Snapshot.ts";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import {initialize} from "./shell.ts";

vi.mock("./commands.ts");

let render: (snapshot: Snapshot) => void;

beforeEach(async () => {
    document.body.innerHTML = '<nav id="organizations"></nav>';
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
