// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import default_icon_url from "./images/zulip-icon-square.svg";
import {button, is_turned_off, plain, start_shell, text} from "./test_shell.ts";

vi.mock("./commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

const a = example_organization("a");
const b = example_organization("b");

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    shell.show(example_snapshot(a, b));
    vi.clearAllMocks();
});

function labels(): string[] {
    return [...document.querySelectorAll(".org")].map((each) => plain(each.ariaLabel!));
}

// jsdom doesn't lay out pages, so this says where each part would be. The button
// for more organizations takes the space of the list.
function lay_out({
    height,
    row_height,
    more_button_height = 0,
}: {
    height: number;
    row_height: number;
    more_button_height?: number;
}): void {
    vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(() =>
        more_button().hidden ? height : height - more_button_height,
    );
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(row_height);
    vi.spyOn(HTMLElement.prototype, "offsetTop", "get").mockImplementation(function (
        this: HTMLElement,
    ) {
        return [...this.parentElement!.children].indexOf(this) * row_height;
    });
}

function more_button(): HTMLElement {
    return document.querySelector<HTMLElement>(".org-more")!;
}

test("the active organization is marked", () => {
    expect(button("a").getAttribute("aria-current")).toBe("page");
    expect(button("b").getAttribute("aria-current")).toBeNull();
});

test("no organization is marked while the settings are open", () => {
    shell.show({...example_snapshot(a, b), view: "settings"});

    expect(document.querySelector('.org[aria-current="page"]')).toBeNull();
    expect(button("Settings").getAttribute("aria-current")).toBe("page");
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

function press_with_alt(key: string, modifiers: KeyboardEventInit = {}): KeyboardEvent {
    const event = new KeyboardEvent("keydown", {
        key,
        altKey: true,
        bubbles: true,
        cancelable: true,
        ...modifiers,
    });
    document.activeElement!.dispatchEvent(event);
    return event;
}

test("Alt with an arrow moves the organization that has the focus", () => {
    const c = example_organization("c");
    shell.show(example_snapshot(a, b, c));
    button("b").focus();

    expect(press_with_alt("ArrowUp").defaultPrevented).toBe(true);
    expect(commands.move_organization).toHaveBeenLastCalledWith("id-of-b", -1);
    vi.clearAllMocks();

    // The new list can come later than the next press.
    press_with_alt("ArrowDown");
    press_with_alt("ArrowDown");
    expect(vi.mocked(commands.move_organization).mock.calls).toEqual([
        ["id-of-b", 1],
        ["id-of-b", 1],
    ]);
    vi.clearAllMocks();

    press_with_alt("ArrowUp", {shiftKey: true});
    press_with_alt("ArrowUp", {altKey: false});
    press_with_alt("ArrowLeft");
    expect(commands.move_organization).not.toHaveBeenCalled();
});

test("an organization that moves keeps the focus and tells its position", () => {
    const c = example_organization("c");
    const announcement = '.rail [aria-live="polite"]';
    shell.show(example_snapshot(a, b, c));
    expect(text(announcement)).toBe("");

    for (const [moved, order, position] of [
        [a, [b, a, c], 2],
        [a, [b, c, a], 3],
        [b, [c, b, a], 2],
        [a, [a, c, b], 1],
    ] as const) {
        button(moved.name).focus();
        const focus = vi.spyOn(HTMLElement.prototype, "focus");
        shell.show({
            ...example_snapshot(...order),
            moved_organization_id: moved.organization_id,
        });

        // WebKit would hide the focus until the next key.
        for (const [options] of focus.mock.calls) {
            expect(options).toEqual({focusVisible: true});
        }
        focus.mockRestore();
        expect(document.activeElement).toBe(button(moved.name));
        expect(text(announcement)).toBe(`${moved.name}: position ${position} of 3`);
    }

    // Another one is gone, so this isn't a move.
    shell.show({...example_snapshot(a, b), moved_organization_id: b.organization_id});
    expect(text(announcement)).toBe("a: position 1 of 3");
});

test("a right-click opens the menu of an organization at the mouse pointer", () => {
    const event = new MouseEvent("contextmenu", {
        bubbles: true,
        cancelable: true,
        button: 2,
        buttons: 2,
        clientX: 30,
        clientY: 90,
    });
    button("b").dispatchEvent(event);

    expect(commands.open_organization_menu).toHaveBeenCalledExactlyOnceWith(
        "id-of-b",
        true,
        1,
        [30, 90],
    );
    expect(event.defaultPrevented).toBe(true);

    // On macOS, a click with Ctrl is a right-click too.
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Mozilla/5.0 (Macintosh)");
    for (const pressed of [
        {button: 2, buttons: 2},
        {ctrlKey: true, buttons: 1},
    ]) {
        button("b").dispatchEvent(new MouseEvent("contextmenu", {bubbles: true, ...pressed}));
        expect(commands.open_organization_menu).toHaveBeenLastCalledWith("id-of-b", true, 1, null);
    }
});

test("the menu that a key opens is at the organization", () => {
    vi.stubGlobal("devicePixelRatio", 1.5);
    const user_agent = vi.spyOn(navigator, "userAgent", "get");
    for (const system of ["X11; Linux x86_64", "Macintosh"]) {
        user_agent.mockReturnValue(`Mozilla/5.0 (${system})`);
        vi.clearAllMocks();

        button("b").dispatchEvent(
            new MouseEvent("contextmenu", {bubbles: true, button: 2, clientX: 30, clientY: 90}),
        );

        expect(commands.open_organization_menu).toHaveBeenCalledExactlyOnceWith(
            "id-of-b",
            false,
            1.5,
            [30, 90],
        );
        // The user goes on there after the menu.
        expect(document.activeElement).toBe(button("b"));
    }
});

test("a right-click on Windows is not a key", () => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Mozilla/5.0 (Windows NT 10.0)");
    const right_click = {bubbles: true, button: 2, clientX: 30, clientY: 90};
    button("b").dispatchEvent(new MouseEvent("contextmenu", right_click));
    expect(commands.open_organization_menu).toHaveBeenLastCalledWith("id-of-b", true, 1, [30, 90]);

    button("b").dispatchEvent(new MouseEvent("contextmenu", {...right_click, button: 0}));
    expect(commands.open_organization_menu).toHaveBeenLastCalledWith("id-of-b", false, 1, [30, 90]);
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
    const has_problem = [...document.querySelectorAll(".org")].map(({classList}) =>
        classList.contains("has-problem"),
    );
    expect(has_problem).toEqual([false, false, true]);
    expect(document.querySelectorAll(".org-problem.is-logged-out")).toHaveLength(1);
    expect(document.querySelector(".org:nth-child(1) .org-problem")).toBeNull();
    expect(document.querySelector(".org:nth-child(2) .org-problem .zi-log-in")).not.toBeNull();
    expect(
        document.querySelector(".org:nth-child(3) .org-problem .zi-exclamation-circle"),
    ).not.toBeNull();
});

test("two accounts on one server have the name of the user", () => {
    shell.show(
        example_snapshot(
            {...a, account: {type: "user", name: "Ada", email: "ada@a.test", mark: "A"}},
            {...b, name: "a", account: {type: "logged_out"}, connection: {type: "logged_out"}},
            {...example_organization("c"), name: "a", account: {type: "unknown"}},
        ),
    );

    expect(labels()).toEqual(["a (Ada)", "a (not logged in)", "a"]);
    const titles = [...document.querySelectorAll<HTMLElement>(".org")].map(({title}) => title);
    expect(titles.map((title) => plain(title))).toEqual(["a (Ada)", "a (not logged in)", "a"]);
    const marks = [...document.querySelectorAll(".org")].map((each) =>
        each.querySelector(".org-account")?.textContent.trim(),
    );
    expect(marks).toEqual(["A", undefined, undefined]);
});

test("without a network, no organization has a mark of its own", () => {
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    const connection = {type: "failed", problem: "unreachable", next_attempt: null} as const;
    shell.show(example_snapshot({...a, connection, unread_count: 3}));

    expect(document.querySelector(".org-problem")).toBeNull();
    expect(labels()).toEqual(["a, 3 unread"]);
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

test("on macOS, the shortcuts have another key", () => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Mozilla/5.0 (Macintosh)");
    shell.show(example_snapshot(a));

    expect(text(".org-shortcut")).toBe("⌘1");
    expect(button("a").getAttribute("aria-keyshortcuts")).toBe("Meta+1");
});

test("an icon that doesn't load is replaced", () => {
    shell.show(example_snapshot({...a, icon_url: "https://a.test/missing.png"}));
    const image = document.querySelector<HTMLImageElement>(".org-icon")!;
    expect(image.src).toBe("https://a.test/missing.png");

    image.dispatchEvent(new Event("error"));

    expect(image.src).toBe(new URL(default_icon_url, document.baseURI).href);

    window.dispatchEvent(new Event("online"));
    expect(image.src).toBe("https://a.test/missing.png");
});

test("an icon that didn't load is tried again when the server is back", () => {
    const with_icon = {...a, icon_url: "https://a.test/icon.png"};
    const connection = {type: "failed", problem: "unreachable", next_attempt: null} as const;
    shell.show(example_snapshot({...with_icon, connection}));
    const image = document.querySelector<HTMLImageElement>(".org-icon")!;
    image.dispatchEvent(new Event("error"));

    // Something else changes.
    shell.show(example_snapshot({...with_icon, connection, unread_count: 1}));
    expect(image.src).toBe(new URL(default_icon_url, document.baseURI).href);

    shell.show(example_snapshot(with_icon));
    expect(image.src).toBe("https://a.test/icon.png");
});

test("a button counts the organizations below the list, and their messages", () => {
    lay_out({height: 74, row_height: 50});
    shell.show(
        example_snapshot(
            a,
            {...b, unread_count: 2},
            {
                ...example_organization("c"),
                unread_count: 3,
            },
        ),
    );

    // The first is visible. The second is more than half hidden.
    expect(more_button().title).toBe("2 more, 5 unread");

    // Now the second is less than half hidden.
    lay_out({height: 76, row_height: 50});
    shell.resize();
    expect(more_button().title).toBe("1 more, 3 unread");
});

test("the button for more organizations hides some of them itself", () => {
    lay_out({height: 80, row_height: 50, more_button_height: 24});
    shell.show(example_snapshot(a, b, example_organization("c")));

    // Without the button, more than half of the second would be visible.
    expect(more_button().title).toBe("2 more");
});

test("the count follows when the user scrolls", () => {
    lay_out({height: 100, row_height: 50});
    shell.show(example_snapshot(a, b, example_organization("c")));
    expect(more_button().title).toBe("1 more");

    const list = document.querySelector(".org-list")!;
    list.scrollTop = 50;
    list.dispatchEvent(new Event("scroll"));

    expect(more_button().hidden).toBe(true);
    list.scrollTop = 0;
});

test("the button for more organizations scrolls the list", () => {
    lay_out({height: 100, row_height: 50});
    shell.show(example_snapshot(a, b, example_organization("c")));
    vi.stubGlobal("matchMedia", () => ({matches: false}));
    const scroll_by = vi.fn();
    document.querySelector(".org-list")!.scrollBy = scroll_by;

    more_button().click();

    expect(scroll_by).toHaveBeenCalledOnce();
});

test.each([
    {is_motion_reduced: false, behavior: "smooth"},
    {is_motion_reduced: true, behavior: "instant"},
])("the list only glides if the user wants motion: %j", ({is_motion_reduced, behavior}) => {
    vi.stubGlobal("matchMedia", (query: string) => ({
        matches: is_motion_reduced && query === "(prefers-reduced-motion: reduce)",
    }));
    const scroll_by = vi.fn();
    document.querySelector(".org-list")!.scrollBy = scroll_by;

    more_button().click();

    expect(scroll_by).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({behavior}));
});

test("the open organization is scrolled into view, also after the settings", () => {
    const scroll_into_view = vi.spyOn(Element.prototype, "scrollIntoView");
    shell.show({...example_snapshot(a, b), active_organization_id: b.organization_id});
    expect(scroll_into_view.mock.contexts).toEqual([button("b")]);

    // The user may have scrolled, so an unrelated change leaves the list alone.
    shell.show({
        ...example_snapshot(a, {...b, unread_count: 1}),
        active_organization_id: b.organization_id,
    });
    expect(scroll_into_view).toHaveBeenCalledOnce();

    const with_b = {...example_snapshot(a, b), active_organization_id: b.organization_id};
    shell.show({...with_b, view: "settings"});
    shell.show(with_b);
    expect(scroll_into_view).toHaveBeenCalledTimes(2);
});

test("the open organization stays in view when the window gets smaller", () => {
    lay_out({height: 100, row_height: 50});
    shell.resize();
    shell.show({...example_snapshot(a, b), active_organization_id: b.organization_id});
    const scroll_into_view = vi.spyOn(Element.prototype, "scrollIntoView").mockClear();

    lay_out({height: 80, row_height: 50});
    // The web view can report this before the new size.
    document.querySelector(".org-list")!.dispatchEvent(new Event("scroll"));
    shell.resize();

    expect(scroll_into_view.mock.contexts).toEqual([button("b")]);
});

test("a new size leaves the list alone if the user has scrolled away", () => {
    lay_out({height: 100, row_height: 50});
    shell.resize();
    const list = document.querySelector(".org-list")!;
    list.scrollTop = 50;
    const c = example_organization("c");
    shell.show({...example_snapshot(a, b, c), active_organization_id: c.organization_id});
    const scroll_into_view = vi.spyOn(Element.prototype, "scrollIntoView").mockClear();
    list.scrollTop = 0;
    list.dispatchEvent(new Event("scroll"));

    lay_out({height: 80, row_height: 50});
    shell.resize();

    expect(scroll_into_view).not.toHaveBeenCalled();
});

test("the button for more organizations is hidden if all of them fit", () => {
    lay_out({height: 100, row_height: 50});
    shell.resize();

    expect(more_button().hidden).toBe(true);
});

test("the buttons for a page need a page", () => {
    shell.show(example_snapshot({...a, can_go_back: true}));
    button("Reload").click();
    button("Go back").click();
    expect(commands.reload_page).toHaveBeenCalledExactlyOnceWith("id-of-a");
    expect(commands.go_back).toHaveBeenCalledExactlyOnceWith("id-of-a");

    button("Go back").focus();
    shell.show(example_snapshot({...a, can_go_back: false}));
    expect(document.activeElement).toBe(button("Go back"));
    button("Go back").click();
    expect(commands.go_back).toHaveBeenCalledOnce();
    expect(is_turned_off("Go back")).toBe(true);

    shell.show({...example_snapshot({...a, can_go_back: true}), view: "settings"});
    expect(is_turned_off("Reload")).toBe(true);
    expect(is_turned_off("Go back")).toBe(true);
});

test.each(["Do not disturb", "Reload", "Go back"])(
    "only a mouse click on %s gives the keyboard to the page",
    (label) => {
        shell.show(example_snapshot({...a, can_go_back: true}));
        // This is what the space bar does.
        button(label).dispatchEvent(new MouseEvent("click", {detail: 0}));
        expect(commands.focus_page).not.toHaveBeenCalled();

        button(label).dispatchEvent(new MouseEvent("click", {detail: 1}));
        expect(commands.focus_page).toHaveBeenCalledOnce();
    },
);

test("the user can't go back while the app shows a problem instead of the page", () => {
    shell.show(
        example_snapshot({
            ...a,
            can_go_back: true,
            connection: {type: "failed", problem: "unreachable", next_attempt: null},
        }),
    );

    expect(is_turned_off("Go back")).toBe(true);
    expect(is_turned_off("Reload")).toBe(false);
});

test.each<Partial<OrganizationSnapshot>>([{is_loading: true}, {connection: {type: "loading"}}])(
    "the button to reload shows that the page is loading: %j",
    (state) => {
        shell.show(example_snapshot({...a, ...state}));

        expect(button("Loading").querySelector(".spin")).not.toBeNull();
    },
);

test.each([
    ["Add organization", "add_organization"],
    ["Settings", "settings"],
] as const)("a button opens %s", (name, view) => {
    button(name).click();

    expect(commands.show_view).toHaveBeenCalledExactlyOnceWith(view);
});

test("a second click on the button to add an organization keeps the focus in the form", () => {
    shell.show({...example_snapshot(a, b), view: "add_organization"});

    button("Add organization").focus();
    button("Add organization").click();

    expect(document.activeElement?.id).toBe("organization-url");
    expect(commands.show_view).not.toHaveBeenCalled();
});

test("a button switches do not disturb", () => {
    const snapshot = example_snapshot(a, b);
    expect(button("Do not disturb").ariaPressed).toBe("false");
    button("Do not disturb").click();
    expect(commands.change_setting).toHaveBeenLastCalledWith("do_not_disturb", true);

    snapshot.settings.settings.do_not_disturb = true;
    shell.show(snapshot);
    expect(button("Do not disturb").ariaPressed).toBe("true");
    button("Do not disturb").click();
    expect(commands.change_setting).toHaveBeenLastCalledWith("do_not_disturb", false);

    snapshot.settings.locked = ["do_not_disturb"];
    shell.show(snapshot);
    expect(is_turned_off("Do not disturb")).toBe(true);
});

test("the user can hide the list", () => {
    const rail = document.querySelector<HTMLElement>(".rail")!;
    expect(rail.hidden).toBe(false);

    const snapshot = example_snapshot(a, b);
    snapshot.settings.settings.show_sidebar = false;
    shell.show(snapshot);

    expect(rail.hidden).toBe(true);
});

test("the rail can get its size before it has something to show", async () => {
    vi.resetModules();
    const {start_shell: start_another_shell} = await import("./test_shell.ts");
    const another_shell = await start_another_shell();

    another_shell.resize();
    another_shell.show(example_snapshot(a));

    expect(labels()).toContain("a");
});
