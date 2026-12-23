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

function announcement(): string {
    return text(".pane > [aria-live=polite] + [aria-live=polite]")!;
}

test("without news, there is no notice", () => {
    expect(document.querySelector(".notice")).toBeNull();
});

test.each(["organization", "add_organization", "settings"] as const)(
    "the user learns that a change wasn't saved while they see %s",
    (view) => {
        shell.show({...example_snapshot(a), view, save_error: "failed"});

        expect(text(".notice[role=alert] p")).toBe(
            "Zulip couldn't save your last change. Check that your disk isn't full, then try again.",
        );
    },
);

test("the user learns which folder the app can't write to", () => {
    shell.show({...example_snapshot(a), save_error: {not_allowed: "/config"}});

    expect(text(".notice p")).toContain("/config");
});

test("a change that wasn't saved can be tried again or given up", () => {
    shell.show({...example_snapshot(a), save_error: "failed"});

    button("Try again").click();
    expect(commands.retry_unsaved_change).toHaveBeenCalledOnce();

    button("Close").click();
    expect(commands.dismiss_unsaved_change).toHaveBeenCalledOnce();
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

test("the user of zulip-desktop learns once that they have to log in again", () => {
    const logged_out = {...a, connection: {type: "logged_out"} as const};
    shell.show(example_snapshot(logged_out));
    expect(document.querySelector(".notice")).toBeNull();

    const imported = {imported_organization_ids: [a.organization_id]};
    const snapshot = {...example_snapshot(logged_out), ...imported};
    shell.show(snapshot);
    expect(text(".notice p")).toBe(
        "This is the new Zulip desktop app. Log in once more to each of your organizations.",
    );
    expect(announcement()).toBe(text(".notice p"));

    shell.show({...example_snapshot(a), ...imported});
    expect(document.querySelector(".notice")).toBeNull();
    // The user added this one later.
    shell.show({...snapshot, imported_organization_ids: ["id-of-b"]});
    expect(document.querySelector(".notice")).toBeNull();

    // An old server can wait until the user has logged in.
    shell.show({...example_snapshot({...logged_out, outdated_version: "3.4"}), ...imported});
    expect(text(".notice p")).toContain("This is the new Zulip desktop app.");

    shell.show(snapshot);
    button("Close").click();
    expect(document.querySelector(".notice")).toBeNull();
    shell.show(snapshot);
    expect(document.querySelector(".notice")).toBeNull();
});

test.each(["organization", "add_organization", "settings"] as const)(
    "the user learns how to leave the full screen, for a moment, while they see %s",
    (view) => {
        const snapshot = {...example_snapshot(a), view, is_full_screen: true};
        shell.show(snapshot);
        vi.advanceTimersByTime(500);
        expect(text(".notice p")).toBe("Press F11 to exit full screen.");

        vi.advanceTimersByTime(2999);
        expect(document.querySelector(".notice")).not.toBeNull();
        vi.advanceTimersByTime(1);
        expect(document.querySelector(".notice")).toBeNull();

        shell.show(snapshot);
        expect(document.querySelector(".notice")).toBeNull();
    },
);

test("the notice about the full screen starts again each time", () => {
    const snapshot = example_snapshot(a);
    shell.show({...snapshot, is_full_screen: true});
    vi.advanceTimersByTime(500);
    expect(document.querySelector(".notice")).not.toBeNull();

    shell.show(snapshot);
    expect(document.querySelector(".notice")).toBeNull();
    shell.show({...snapshot, is_full_screen: true});
    expect(document.querySelector(".notice")).toBeNull();
});

test("a video in full screen has no notice", () => {
    const snapshot = example_snapshot(a);
    // The app learns about the video a moment after the window covers the screen.
    shell.show({...snapshot, is_full_screen: true});
    vi.advanceTimersByTime(499);
    shell.show(snapshot);

    vi.advanceTimersByTime(3000);
    expect(document.querySelector(".notice")).toBeNull();
    expect(announcement()).toBe("");
});

test("the most important notice is shown first", () => {
    const old = {...example_organization("very-old"), outdated_version: "3.4"};
    const snapshot = {...example_snapshot(old), is_full_screen: true};

    shell.show({...snapshot, save_error: "failed"});
    vi.advanceTimersByTime(500);
    expect(text(".notice")).toContain("couldn't save");
    // An alert says itself.
    expect(announcement()).toBe("");

    shell.show(snapshot);
    expect(text(".notice")).toContain("full screen");
    expect(announcement()).toBe(text(".notice p"));

    vi.advanceTimersByTime(3000);
    expect(text(".notice")).toContain("very-old.test runs an outdated");
    expect(announcement()).toBe(text(".notice p"));

    // It is about the organization only.
    shell.show({...snapshot, view: "settings"});
    expect(document.querySelector(".notice")).toBeNull();
});

test("closing a notice gives the keyboard to what is below it", () => {
    shell.show({...example_snapshot(a), save_error: "failed"});
    button("Close").focus();
    shell.show(example_snapshot(a));
    expect(commands.activate_organization).toHaveBeenCalledExactlyOnceWith("id-of-a");

    shell.show({...example_snapshot(a), view: "settings", save_error: "failed"});
    button("Close").focus();
    shell.show({...example_snapshot(a), view: "settings"});
    expect(document.activeElement).toBe(document.querySelector("main"));
    expect(commands.activate_organization).toHaveBeenCalledOnce();
});
