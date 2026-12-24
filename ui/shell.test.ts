// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import {is_menu_open_from_key} from "./rail.ts";
import {announcement, button, plain, press, start_shell, text} from "./test_shell.ts";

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

    expect(commands.place_page).toHaveBeenCalledExactlyOnceWith(
        {
            top: 30,
            right: 0,
            bottom: 0,
            left: 60,
        },
        1,
    );
});

test("the page of an organization keeps its place with other pixels", () => {
    shell.show(example_snapshot(a));

    for (const ratio of [2, 1]) {
        shell.change_pixel_ratio(ratio);
        expect(commands.place_page).toHaveBeenLastCalledWith(expect.anything(), ratio);
    }

    shell.show({...example_snapshot(a), view: "settings"});
    vi.clearAllMocks();
    shell.change_pixel_ratio(1);
    expect(commands.place_page).not.toHaveBeenCalled();
});

test("the page of an organization is hidden while the shell shows something else", () => {
    shell.show(
        example_snapshot({
            ...a,
            connection: {type: "failed", problem: "unreachable", next_attempt: null},
        }),
    );

    expect(document.querySelector(".web-area")).toBeNull();
    expect(commands.place_page).toHaveBeenCalledExactlyOnceWith(null, 1);
});

test("the title says what the app shows", () => {
    expect(plain(document.title)).toBe("Zulip - a");

    shell.show({...example_snapshot(a), view: "settings"});
    expect(document.title).toBe("Zulip - Settings");

    shell.show(example_snapshot());
    expect(document.title).toBe("Zulip - Add organization");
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

test.each(["add_organization", "settings"] as const)("Escape leaves %s", (view) => {
    shell.show({...example_snapshot(a), view});

    press("Escape");

    expect(commands.show_view).toHaveBeenCalledExactlyOnceWith("organization");
});

test("settings that the menu opens have the focus", () => {
    expect(document.activeElement).toBe(document.body);
    shell.show({...example_snapshot(a), view: "settings"});
    expect(document.activeElement).toBe(document.querySelector("main"));

    // Another control in the rail has nothing to do with them.
    shell.show(example_snapshot(a));
    button("a").focus();
    shell.show({...example_snapshot(a), view: "settings"});
    expect(document.activeElement).toBe(document.querySelector("main"));

    // The button in the rail keeps it.
    shell.show(example_snapshot(a));
    const settings_button = button("Settings");
    settings_button.focus();
    shell.show({...example_snapshot(a), view: "settings"});
    expect(document.activeElement).toBe(settings_button);
});

test("the shell appears once it knows the theme", () => {
    // As in index.html.
    document.body.hidden = true;

    shell.show(example_snapshot(a));

    expect(document.body.hidden).toBe(false);
});

test("F6 moves the keyboard between the rail and the page", () => {
    // Rust sends this if the page of an organization had the keyboard.
    window.dispatchEvent(new Event("focus-rail"));
    expect(document.activeElement).toBe(button("a"));
    press("F6");
    expect(commands.focus_page).toHaveBeenCalledOnce();

    shell.show({...example_snapshot(a), view: "settings"});
    press("F6");
    expect(document.activeElement).toBe(button("Settings"));
    press("F6");
    expect(document.activeElement).toBe(document.querySelector("main"));
});

test("a control loses the focus when the page takes the keyboard", () => {
    button("a").focus();
    window.dispatchEvent(new Event("blur"));
    expect(document.activeElement).toBe(document.body);

    // Another app has the keyboard only for a while.
    shell.show({...example_snapshot(a), view: "settings"});
    button("Settings").focus();
    window.dispatchEvent(new Event("blur"));
    expect(document.activeElement).toBe(button("Settings"));
});

test("a menu that a key opened doesn't matter anymore once it has closed", async () => {
    vi.mocked(commands.open_organization_menu).mockResolvedValue();
    button("a").focus();
    button("a").dispatchEvent(new MouseEvent("contextmenu", {bubbles: true}));
    await vi.waitUntil(() => !is_menu_open_from_key());

    window.dispatchEvent(new Event("blur"));
    window.dispatchEvent(new Event("focus"));

    expect(document.activeElement).toBe(document.body);
});

test("the list has the keyboard again after a menu that a key opened", () => {
    let is_menu_open = true;
    vi.mocked(commands.open_organization_menu).mockImplementation(async () => {
        await vi.waitUntil(() => !is_menu_open);
    });
    const open_menu = (event: MouseEventInit): void => {
        button("a").focus();
        button("a").dispatchEvent(new MouseEvent("contextmenu", {bubbles: true, ...event}));
        window.dispatchEvent(new Event("blur"));
        expect(document.activeElement).toBe(document.body);
    };
    open_menu({buttons: 0});
    window.dispatchEvent(new Event("focus"));
    expect(document.activeElement).toBe(button("a"));

    // After a click, the page gets it.
    open_menu({buttons: 2});
    window.dispatchEvent(new Event("focus"));
    expect(document.activeElement).toBe(document.body);

    // The page has had the keyboard since that menu.
    open_menu({buttons: 0});
    is_menu_open = false;
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    shell.show(
        example_snapshot({
            ...a,
            connection: {type: "failed", problem: "unreachable", next_attempt: null},
        }),
    );
    expect(document.activeElement).toBe(document.querySelector("main"));
});

test("a screen reader says what is wrong with the organization that opens", () => {
    // The page of the organization had the keyboard.
    window.dispatchEvent(new Event("blur"));
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    shell.show(
        example_snapshot({
            ...a,
            connection: {type: "failed", problem: "unreachable", next_attempt: null},
        }),
    );

    const main = document.querySelector("main")!;
    expect(document.activeElement).toBe(main);
    const read = (attribute: string): string =>
        main
            .getAttribute(attribute)!
            .split(" ")
            .map((id) => text(`#${id}`))
            .join(" ");
    expect(read("aria-labelledby")).toBe("a Can't connect");
    expect(read("aria-describedby")).toMatch(/^The server may be down/);
    // This would begin the same once more.
    expect(announcement()).toBe("");
});

test("a problem gets the focus together with the window", () => {
    window.dispatchEvent(new Event("blur"));
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    shell.show(
        example_snapshot({
            ...a,
            connection: {type: "failed", problem: "unreachable", next_attempt: null},
        }),
    );
    expect(document.activeElement).toBe(document.body);

    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    window.dispatchEvent(new Event("focus"));
    expect(document.activeElement).toBe(document.querySelector("main"));

    // What the user chose keeps it.
    button("Try now").focus();
    window.dispatchEvent(new Event("focus"));
    expect(document.activeElement).toBe(button("Try now"));
});

test("on Linux, the app lets a screen reader say every message", async () => {
    const announced = (): string[] =>
        vi.mocked(commands.announce).mock.calls.map(([message]) => plain(message));
    const with_failure = {...example_snapshot(a), save_error: "failed" as const};
    shell.show(with_failure);
    await vi.waitFor(() => {
        expect(announced()).toEqual([expect.stringMatching(/^Zulip couldn't save/)]);
    });

    // It is still there, and nothing about it is new.
    shell.show(with_failure);
    shell.show({...example_snapshot(a), is_full_screen: true});
    await vi.waitFor(() => {
        expect(announced().slice(1)).toEqual(["Press F11 to exit full screen."]);
    });
});

test("Alt shows the menu bar", () => {
    window.dispatchEvent(new KeyboardEvent("keydown", {key: "Alt"}));
    window.dispatchEvent(new KeyboardEvent("keyup", {key: "Alt"}));

    expect(commands.show_menu_bar).toHaveBeenCalledOnce();
});

test("copying nothing keeps what was copied before", () => {
    const event = new KeyboardEvent("keydown", {
        key: "c",
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
    });

    expect(button("a").dispatchEvent(event)).toBe(false);
});

test("without the rail, F6 moves the keyboard to a notice", () => {
    const snapshot = {...example_snapshot(a), save_error: "failed" as const};
    snapshot.settings.settings.show_sidebar = false;
    shell.show(snapshot);

    press("F6");

    expect(document.activeElement).toBe(button("Try again"));
});

test("the page keeps the keyboard if F6 finds nothing else", () => {
    const snapshot = example_snapshot(a);
    snapshot.settings.settings.show_sidebar = false;
    shell.show(snapshot);

    window.dispatchEvent(new Event("focus-rail"));

    expect(commands.focus_page).toHaveBeenCalledOnce();
});

test("Escape does nothing where there is nothing to leave", () => {
    press("Escape");
    shell.show(example_snapshot());
    press("Escape");

    expect(commands.show_view).not.toHaveBeenCalled();
});

test("the keyboard is at the organization after the rail is hidden", () => {
    document.querySelector<HTMLElement>(".rail .org")!.focus();
    const snapshot = example_snapshot(a);
    snapshot.settings.settings.show_sidebar = false;

    shell.show(snapshot);

    expect(commands.activate_organization).toHaveBeenCalledExactlyOnceWith("id-of-a");
});

test("organizations with a problem are tried again when the network is back", () => {
    window.dispatchEvent(new Event("online"));

    expect(commands.retry_connection).toHaveBeenCalledExactlyOnceWith(null);
});

test("the app shows at once that the network is gone", () => {
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    window.dispatchEvent(new Event("offline"));
    expect(document.querySelector(".rail")!.classList).toContain("is-offline");

    vi.restoreAllMocks();
    window.dispatchEvent(new Event("online"));
    expect(document.querySelector(".rail")!.classList).not.toContain("is-offline");
});

test.each([{isComposing: true}, {keyCode: 229}])(
    "Escape that ends the input of a character does nothing else: %j",
    (composition) => {
        shell.show({...example_snapshot(a), view: "add_organization"});

        document.body.dispatchEvent(
            new KeyboardEvent("keydown", {key: "Escape", bubbles: true, ...composition}),
        );

        expect(commands.show_view).not.toHaveBeenCalled();
    },
);

test("only a text field has the menu of the web view", () => {
    shell.show({...example_snapshot(a), view: "add_organization"});
    const opens_menu = (selector: string): boolean =>
        document
            .querySelector(selector)!
            .dispatchEvent(new MouseEvent("contextmenu", {bubbles: true, cancelable: true}));

    expect(opens_menu("h1")).toBe(false);
    expect(opens_menu("input")).toBe(true);
});

test("each organization has a loading page of its own", () => {
    const loading = {connection: {type: "loading"}} as const;
    const b = {...example_organization("b"), ...loading};
    const snapshot = example_snapshot({...a, ...loading}, b);
    shell.show(snapshot);
    const first_page = document.querySelector("main");

    shell.show({...snapshot, active_organization_id: b.organization_id});

    expect(document.querySelector("main")).not.toBe(first_page);
});
