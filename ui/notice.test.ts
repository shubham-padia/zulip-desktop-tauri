// @vitest-environment jsdom
import {afterEach, beforeAll, beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import {button, start_shell, text} from "./test_shell.ts";

vi.mock("./commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

const a = example_organization("a");

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    vi.useFakeTimers();
    vi.clearAllMocks();
    shell.show(example_snapshot(a));
});

afterEach(() => {
    vi.useRealTimers();
});

test("without news, there is no notice", () => {
    expect(document.querySelector(".notice")).toBeNull();
});

test("the user learns about an old server once", () => {
    const snapshot = example_snapshot({
        ...example_organization("old"),
        outdated_version: "3.4",
    });
    shell.show(snapshot);
    expect(text(".notice p")).toBe(
        "old.test runs an outdated Zulip Server version 3.4. It may not fully work in this app.",
    );

    button("Close").click();
    expect(document.querySelector(".notice")).toBeNull();

    shell.show(snapshot);
    expect(document.querySelector(".notice")).toBeNull();
});

test("closing a notice gives the keyboard to the page", () => {
    shell.show(example_snapshot({...example_organization("older"), outdated_version: "3.4"}));
    button("Close").focus();
    button("Close").click();

    expect(commands.activate_organization).toHaveBeenCalledExactlyOnceWith("id-of-older");
});
