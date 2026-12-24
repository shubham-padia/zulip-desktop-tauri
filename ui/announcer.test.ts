// @vitest-environment jsdom
import {beforeEach, expect, test, vi} from "vitest";

import {announce_live_regions} from "./announcer.ts";
import * as commands from "./commands.ts";

vi.mock("./commands.ts");

document.body.innerHTML = '<div id="page"></div><p aria-live="polite">Two <b>new</b></p>';
const page = document.querySelector("#page")!;
const region = document.querySelector("p")!;
announce_live_regions(document.body);

// The observer hears of changes after the current code.
async function announced(): Promise<string[]> {
    await Promise.resolve();
    return vi.mocked(commands.announce).mock.calls.map(([text]) => text);
}

beforeEach(() => {
    vi.clearAllMocks();
});

test("a screen reader says the whole region when a part of its text changes", async () => {
    region.querySelector("b")!.firstChild!.nodeValue = "\n  old ";

    expect(await announced()).toEqual(["Two old"]);
});

test("a screen reader says a region once for several changes", async () => {
    region.prepend("Now ");
    region.append(" messages");

    expect(await announced()).toEqual(["Now Two old messages"]);
});

test("a screen reader says an alert that appears together with other elements", async () => {
    page.innerHTML = '<form><p role="alert">Wrong</p><p role="status">Loading</p></form>';

    expect(await announced()).toEqual(["Wrong"]);
});

test("a screen reader says nothing about a region that is gone or empty", async () => {
    const status = page.querySelector('[role="status"]')!;
    status.textContent = "Done";
    status.remove();
    region.textContent = " ";

    expect(await announced()).toEqual([]);
});
