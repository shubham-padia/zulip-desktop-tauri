// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {OrganizationSnapshot} from "../../generated/OrganizationSnapshot.ts";
import type {Settings} from "../../generated/Settings.ts";
import type {Snapshot} from "../../generated/Snapshot.ts";
import * as commands from "../commands.ts";
import {example_organization, example_snapshot} from "../example_state.ts";
import {announcement, button, plain, press, start_shell, text, type_into} from "../test_shell.ts";

import {show_section} from "./state.ts";

vi.mock("../commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

const SEARCH = ".settings-search input";
const a = example_organization("a");

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    vi.resetAllMocks();
    show_section("general");
    shell.show(settings());
});

function settings(changes: Partial<Settings> = {}, locked: (keyof Settings)[] = []): Snapshot {
    const snapshot = example_snapshot(a);
    return {
        ...snapshot,
        view: "settings",
        settings: {settings: {...snapshot.settings.settings, ...changes}, locked},
    };
}

function theme_options(): HTMLInputElement[] {
    return [...document.querySelectorAll<HTMLInputElement>("input[name=theme]")];
}

function headings(): (string | undefined)[] {
    return [...document.querySelectorAll("main h2")].map((each) => each.textContent.trim());
}

test("a button opens its section", () => {
    button("Organizations").click();

    expect(text("header h2")).toBe("Organizations");
    expect(button("Organizations").getAttribute("aria-current")).toBe("page");
    expect(button("General").getAttribute("aria-current")).toBeNull();
});

test("the keyboard can scroll the shortcuts, which have no control", () => {
    const main = (): HTMLElement => document.querySelector("main")!;
    expect(main().tabIndex).toBe(-1);

    button("Shortcuts").click();
    expect(main().tabIndex).toBe(0);
    expect(main().getAttribute("aria-labelledby")).toBe(document.querySelector("header h2")!.id);

    type_into(SEARCH, "hard reload");
    expect(main().tabIndex).toBe(0);
});

test("a section ends the search", () => {
    type_into(SEARCH, "theme");
    button("Organizations").click();

    expect(document.querySelector<HTMLInputElement>(SEARCH)!.value).toBe("");
    expect(text("header h2")).toBe("Organizations");
});

test("the arrow keys move between the sections", () => {
    button("General").focus();

    press("ArrowDown");
    expect(document.activeElement).toBe(button("Notifications"));

    press("ArrowUp");
    expect(document.activeElement).toBe(button("General"));
    press("ArrowUp");
    expect(document.activeElement).toBe(button("General"));
});

test("the search looks through every section", () => {
    type_into(SEARCH, "A.TEST");
    expect(headings()).toEqual(["Organizations"]);
    expect(text("header h2")).toBe("Search results");
    expect(announcement()).toBe("1 setting found");

    type_into(SEARCH, "menu bar");
    expect(headings()).toEqual(["General"]);

    type_into(SEARCH, "organization list");
    expect(headings()).toEqual(["General", "Shortcuts"]);

    // The words can have others between them.
    type_into(SEARCH, "mute sounds");
    expect(headings()).toEqual(["Notifications"]);
    expect(announcement()).toBe("1 setting found");

    type_into(SEARCH, "download folder");
    expect(headings()).toContain("Files");

    type_into(SEARCH, "nothing like this");
    expect(text("main")).toBe("No settings match “nothing like this”.");
    expect(announcement()).toBe(text("main"));

    press("Escape");
    expect(announcement()).toBe("");
});

test("Escape ends the search first, and then closes the settings", () => {
    type_into(SEARCH, "theme");

    press("Escape");
    expect(document.querySelector<HTMLInputElement>(SEARCH)!.value).toBe("");
    expect(text("header h2")).toBe("General");
    expect(commands.show_view).not.toHaveBeenCalled();

    press("Escape");
    expect(commands.show_view).toHaveBeenCalledExactlyOnceWith("organization");
});

test("the settings lead back to adding an organization, with what the user typed", () => {
    const snapshot = example_snapshot(a);
    shell.show({...snapshot, view: "add_organization"});
    const input = document.querySelector<HTMLInputElement>("main input")!;
    type_into(`#${input.id}`, "typed.test");
    shell.show({...snapshot, view: "settings"});

    press("Escape");
    expect(commands.show_view).toHaveBeenCalledExactlyOnceWith("add_organization");
    shell.show({...snapshot, view: "add_organization"});

    expect(document.querySelector<HTMLInputElement>("main input")!.value).toBe("typed.test");
});

test("a button opens the settings of the organization", () => {
    button("a settings").click();

    expect(commands.open_organization_settings).toHaveBeenCalledExactlyOnceWith("id-of-a");
});

test("the theme can be changed", () => {
    expect(theme_options().map((option) => option.checked)).toEqual([true, false, false]);

    theme_options()[2]!.click();

    expect(commands.change_setting).toHaveBeenCalledExactlyOnceWith("theme", "dark");
});

function checkbox(name: keyof Settings): HTMLInputElement {
    return document.querySelector<HTMLInputElement>(`#setting-${name}`)!;
}

test("a checkbox changes its setting", () => {
    expect(checkbox("show_sidebar").checked).toBe(true);

    checkbox("show_sidebar").click();

    expect(commands.change_setting).toHaveBeenCalledExactlyOnceWith("show_sidebar", false);
});

test("the user learns what quitting means before it happens", () => {
    shell.show(settings({quit_on_close: false}));
    expect(document.querySelector("#setting-quit_on_close-hint")).toBeNull();

    shell.show(settings({quit_on_close: true}));
    expect(document.querySelector("#setting-quit_on_close-hint")!.textContent).toBe(
        "You won't get notifications while Zulip is closed.",
    );
});

test("a checkbox of the administrator can't be changed", () => {
    shell.show(settings({start_at_login: true}, ["start_at_login"]));

    expect(checkbox("start_at_login").checked).toBe(true);
    expect(checkbox("start_at_login").disabled).toBe(true);
    expect(text("#setting-start_at_login-lock")).toBe("Set by your administrator");
});

test("do not disturb decides about the alerts", () => {
    show_section("notifications");
    shell.show(settings({do_not_disturb: true, show_notifications: true, mute_sounds: false}));

    expect(checkbox("show_notifications").checked).toBe(false);
    expect(checkbox("show_notifications").disabled).toBe(true);
    expect(checkbox("mute_sounds").checked).toBe(true);
    expect(text("#setting-mute_sounds-hint")).toBe("Set by Do not disturb.");
    expect(checkbox("show_unread_badge").disabled).toBe(false);

    // Then the administrator is the reason.
    shell.show(settings({do_not_disturb: true}, ["mute_sounds"]));
    expect(text("#setting-mute_sounds-lock")).toBe("Set by your administrator");
    expect(document.querySelector("#setting-mute_sounds-hint")).toBeNull();
});

test("a change that fails is undone on the page", async () => {
    vi.spyOn(console, "error").mockReturnValue();
    vi.mocked(commands.change_setting).mockRejectedValue({not_saved: "failed"});

    theme_options()[2]!.click();

    await vi.waitFor(() => {
        expect(theme_options().map((option) => option.checked)).toEqual([true, false, false]);
    });
});

test("the choice stays while it is saved", async () => {
    vi.useFakeTimers();
    vi.mocked(commands.change_setting).mockImplementation(async () => {
        await new Promise((resolve) => {
            setTimeout(resolve, 1000);
        });
    });
    theme_options()[2]!.click();

    // An unrelated change comes before the answer.
    const snapshot = settings();
    shell.show({...snapshot, organizations: [{...a, unread_count: 1}]});
    expect(theme_options().map((option) => option.checked)).toEqual([false, false, true]);

    // Then the app decides again.
    await vi.runAllTimersAsync();
    shell.show(settings({theme: "light"}));
    expect(theme_options().map((option) => option.checked)).toEqual([false, true, false]);
    vi.useRealTimers();
});

test("a setting of the administrator can't be changed", () => {
    shell.show(settings({theme: "light"}, ["theme"]));

    expect(theme_options().map((option) => option.disabled)).toEqual([true, true, true]);
    const description = document
        .querySelector("[role=radiogroup]")!
        .getAttribute("aria-describedby")!;
    expect(description.split(" ").map((id) => text(`#${id}`))).toContain(
        "Set by your administrator",
    );
});

test("without organizations, the list says so", () => {
    show_section("organizations");
    shell.show({...example_snapshot(), view: "settings"});
    expect(text("main p")).toBe("No organizations yet.");

    // The rail has a button with this name too.
    document.querySelector<HTMLElement>("main .actions button")!.click();
    expect(commands.show_view).toHaveBeenCalledExactlyOnceWith("add_organization");

    shell.show({...example_snapshot(a), view: "settings"});
    expect(text("main p")).toBeUndefined();
});

test("an organization can be disconnected, unless an administrator added it", () => {
    show_section("organizations");
    shell.show({
        ...example_snapshot(a, {...example_organization("b"), can_disconnect: false}),
        view: "settings",
    });

    const [first, second] = document.querySelectorAll(".organizations li");
    // The name can be in a language that goes from right to left.
    expect(first!.querySelector("bdi")!.textContent).toBe("a");
    expect(second!.textContent).toContain("Added by your administrator");
    expect(second!.querySelector("button")).toBeNull();

    first!.querySelector("button")!.click();
    expect(commands.disconnect_organization).toHaveBeenCalledExactlyOnceWith("id-of-a");
});

test("the list tells two accounts on one server apart", () => {
    show_section("organizations");
    const account = {type: "user", name: "Ada", email: "ada@a.test", mark: "A"} as const;
    shell.show({
        ...example_snapshot({...a, account}, {...a, organization_id: "b", account: null}),
        view: "settings",
    });

    const [first, second] = document.querySelectorAll(".organizations li");
    expect(plain(first!.querySelector("b")!.textContent)).toBe("a (Ada)");
    expect(first!.textContent).toContain("ada@a.test");
    expect(second!.querySelector("b")!.textContent).toBe("a");
    expect(second!.querySelectorAll("small")).toHaveLength(1);
    expect(plain(first!.querySelector("button")!.ariaLabel!)).toBe("Disconnect a (Ada)");
    button("a (Ada) settings").click();
    expect(commands.open_organization_settings).toHaveBeenCalledExactlyOnceWith("id-of-a");

    show_section("general");
    for (const query of ["ada@a.test", "a (Ada)"]) {
        type_into(SEARCH, query);
        expect(headings()).toEqual(["Organizations"]);
    }
});

test("the list says which organization has a problem", () => {
    show_section("organizations");
    shell.show({
        ...example_snapshot({...a, connection: {type: "logged_out"}}),
        view: "settings",
    });

    expect(text(".organizations .problem")).toBe("Logged out");
});

test("after an organization is gone, the keyboard is at the next thing to use", () => {
    show_section("organizations");
    const b = example_organization("b");
    const show = (...organizations: OrganizationSnapshot[]): void => {
        shell.show({...example_snapshot(...organizations), view: "settings"});
    };
    show(a, b);
    button("Disconnect a").focus();

    show(b);
    expect(document.activeElement).toBe(button("Disconnect b"));

    show();
    expect(document.activeElement).toBe(document.querySelector("main .actions button"));
});
