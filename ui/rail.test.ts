// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import default_icon_url from "./images/zulip-icon-square.svg";
import {button, plain, start_shell, text} from "./test_shell.ts";

vi.mock("./commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

const a = example_organization("a");
const b = example_organization("b");

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    vi.restoreAllMocks();
    shell.show(example_snapshot(a, b));
    vi.clearAllMocks();
});

function labels(): string[] {
    return [...document.querySelectorAll(".org")].map((each) => plain(each.ariaLabel!));
}

test("the active organization is marked", () => {
    expect(button("a").getAttribute("aria-current")).toBe("page");
    expect(button("b").getAttribute("aria-current")).toBeNull();
});

test("the focus stays where it is when something changes", () => {
    button("b").focus();

    shell.show(example_snapshot(example_organization("c"), b));

    expect(labels()).toEqual(["c", "b"]);
    expect(document.activeElement).toBe(button("b"));
});

test("a click activates an organization", () => {
    button("b").click();

    expect(commands.activate_organization).toHaveBeenCalledExactlyOnceWith("id-of-b");
});

test("a right-click opens the menu of an organization at the mouse pointer", () => {
    const event = new MouseEvent("contextmenu", {
        bubbles: true,
        cancelable: true,
        button: 2,
        buttons: 2,
    });
    button("b").dispatchEvent(event);

    expect(commands.open_organization_menu).toHaveBeenCalledExactlyOnceWith("id-of-b", null);
    expect(event.defaultPrevented).toBe(true);

    // On macOS, this is a right-click too.
    button("b").dispatchEvent(
        new MouseEvent("contextmenu", {bubbles: true, ctrlKey: true, buttons: 1}),
    );
    expect(commands.open_organization_menu).toHaveBeenLastCalledWith("id-of-b", null);
});

test("the menu that a key opens is at the organization", () => {
    button("b").dispatchEvent(
        new MouseEvent("contextmenu", {bubbles: true, button: 2, clientX: 30, clientY: 90}),
    );

    expect(commands.open_organization_menu).toHaveBeenCalledExactlyOnceWith("id-of-b", [30, 90]);
});

test("the label tells about unread messages or a problem", () => {
    const with_state = (state: Partial<OrganizationSnapshot>): OrganizationSnapshot => ({
        ...a,
        organization_id: JSON.stringify(state),
        ...state,
    });
    shell.show(
        example_snapshot(
            with_state({unread_count: 1204}),
            with_state({connection: {type: "logged_out"}, unread_count: 3}),
            with_state({
                connection: {type: "failed", problem: "unreachable", next_attempt: null},
            }),
        ),
    );

    expect(labels()).toEqual(["a, 1,204 unread", "a, logged out, 3 unread", "a, can't connect"]);
    expect(text(".org .count")).toBe("1K+");
    expect(document.querySelector(".org:nth-child(1) .org-problem")).toBeNull();
    expect(document.querySelector(".org:nth-child(2) .org-problem .zi-log-in")).not.toBeNull();
    expect(
        document.querySelector(".org:nth-child(3) .org-problem .zi-exclamation-circle"),
    ).not.toBeNull();
});

test("only the first nine organizations have a shortcut", () => {
    const names = [..."abcdefghij"];
    shell.show(example_snapshot(...names.map((name) => example_organization(name))));

    const shortcuts = [...document.querySelectorAll(".org-shortcut")];
    expect(shortcuts.at(8)!.textContent).toBe("Ctrl+9");
    expect(shortcuts.at(9)!.textContent).toBe("");
    // The label hides that text from screen readers.
    expect(button("i").getAttribute("aria-keyshortcuts")).toBe("Control+9");
    expect(button("j").getAttribute("aria-keyshortcuts")).toBeNull();
});

test("an icon that doesn't load is replaced", () => {
    shell.show(example_snapshot({...a, icon_url: "https://a.test/missing.png"}));
    const image = document.querySelector<HTMLImageElement>(".org-icon")!;
    expect(image.src).toBe("https://a.test/missing.png");

    image.dispatchEvent(new Event("error"));

    expect(image.src).toBe(new URL(default_icon_url, document.baseURI).href);
});

test("the open organization is scrolled into view", () => {
    const scroll_into_view = vi.spyOn(Element.prototype, "scrollIntoView");
    shell.show({...example_snapshot(a, b), active_organization_id: b.organization_id});
    expect(scroll_into_view.mock.contexts).toEqual([button("b")]);

    // The user may have scrolled, so an unrelated change leaves the list alone.
    shell.show({
        ...example_snapshot(a, {...b, unread_count: 1}),
        active_organization_id: b.organization_id,
    });
    expect(scroll_into_view).toHaveBeenCalledOnce();
});
