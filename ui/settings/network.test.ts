// @vitest-environment jsdom
import {beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {Settings} from "../../generated/Settings.ts";
import type {Snapshot} from "../../generated/Snapshot.ts";
import * as commands from "../commands.ts";
import {example_snapshot} from "../example_state.ts";
import {get_platform} from "../platform.ts";
import {button, is_turned_off, press, start_shell, text, type_into} from "../test_shell.ts";

import {show_section} from "./settings_state.ts";

vi.mock("../commands.ts");
vi.mock("../platform.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

const MODE = "#setting-proxy_mode";
const PAC_URL = "#setting-proxy_pac_url";
const RULES = "#setting-proxy_rules";
const BYPASS = "#setting-proxy_bypass";
const PROXY_SETTINGS: (keyof Settings)[] = [
    "proxy_mode",
    "proxy_pac_url",
    "proxy_rules",
    "proxy_bypass",
];

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    vi.resetAllMocks();
    vi.mocked(get_platform).mockReturnValue("windows");
    show_section("network");
    show({});
});

function value(id: string): string {
    return document.querySelector<HTMLInputElement>(id)!.value;
}

function save(): void {
    button("Save changes").click();
}

function save_later(): void {
    vi.mocked(commands.change_settings).mockImplementation(async () => {
        await new Promise((resolve) => {
            setTimeout(resolve, 0);
        });
    });
}

function show(
    settings: Partial<Settings>,
    changes: Partial<Snapshot> = {},
    locked: (keyof Settings)[] = [],
): void {
    const snapshot = example_snapshot();
    shell.show({
        ...snapshot,
        ...changes,
        view: "settings",
        settings: {settings: {...snapshot.settings.settings, ...settings}, locked},
    });
}

function mode_select(): HTMLSelectElement {
    return document.querySelector<HTMLSelectElement>(MODE)!;
}

function choose(mode: string): void {
    mode_select().value = mode;
    mode_select().dispatchEvent(new Event("change", {bubbles: true}));
}

function modes(): string[] {
    return [...mode_select().options].map(({value}) => value);
}

function field_ids(): string[] {
    return [...document.querySelectorAll("main input")].map(({id}) => `#${id}`);
}

test("the system decides which settings there are", () => {
    show({proxy_mode: "manual"});
    expect(modes()).toEqual(["direct", "system", "manual"]);
    expect(field_ids()).toEqual([PAC_URL, RULES, BYPASS]);

    vi.mocked(get_platform).mockReturnValue("linux");
    show({proxy_mode: "manual"});
    expect(modes()).toEqual(["direct", "system", "manual"]);
    expect(field_ids()).toEqual([RULES, BYPASS]);

    vi.mocked(get_platform).mockReturnValue("macos");
    show({proxy_mode: "manual"});
    expect(modes()).toEqual(["system", "manual"]);
    expect(field_ids()).toEqual([RULES]);
});

test("a setting that does not work on this system is shown until the user changes it", () => {
    vi.mocked(get_platform).mockReturnValue("macos");
    show({proxy_mode: "direct"}, {proxy_problem: "direct_unsupported"});

    expect(mode_select().value).toBe("direct");
    expect(text("#setting-proxy_mode-error")).toContain("organizations won't load");
    expect(mode_select().getAttribute("aria-describedby")).toBe("setting-proxy_mode-error");
});

test("a choice without fields is saved at once", () => {
    choose("direct");

    expect(commands.change_setting).toHaveBeenCalledExactlyOnceWith("proxy_mode", "direct");
});

test("going back to the saved mode hides the fields", () => {
    choose("manual");
    expect(field_ids()).toEqual([PAC_URL, RULES, BYPASS]);

    // The app sends no new state, because nothing changed.
    choose("system");

    expect(field_ids()).toEqual([]);
    expect(document.querySelector(".actions")).toBeNull();
    expect(commands.change_setting).not.toHaveBeenCalled();
});

test("a new mode shows until the app has saved it", async () => {
    vi.mocked(commands.change_setting).mockImplementation(async () => {
        await new Promise((resolve) => {
            setTimeout(resolve, 0);
        });
    });
    choose("direct");

    show({});

    expect(mode_select().value).toBe("direct");
    // The app decides once it has answered.
    await vi.waitFor(() => {
        expect(mode_select().value).toBe("system");
    });
});

test("the manual settings are saved together", async () => {
    choose("manual");
    expect(is_turned_off("Save changes")).toBe(true);
    type_into(RULES, " a.test:8080 ");
    type_into(BYPASS, "b.test");
    save();
    // The first one is not saved yet.
    save();

    expect(commands.change_settings).toHaveBeenCalledExactlyOnceWith({
        proxy_mode: "manual",
        proxy_pac_url: null,
        proxy_rules: "a.test:8080",
        proxy_bypass: "b.test",
    });
    show({proxy_mode: "manual", proxy_rules: "a.test:8080", proxy_bypass: "b.test"});
    await vi.waitFor(() => {
        expect(is_turned_off("Save changes")).toBe(true);
    });
    expect(value(RULES)).toBe("a.test:8080");
});

test("what the user types during a save stays", async () => {
    save_later();
    choose("manual");
    type_into(RULES, "a.test:8080");
    type_into(BYPASS, "a.test");
    save();
    type_into(RULES, "b.test:8080");

    // The app can change what it saves.
    show({proxy_mode: "manual", proxy_rules: "a.test:8080", proxy_bypass: "saved.test"});

    await vi.waitFor(() => {
        expect(value(BYPASS)).toBe("saved.test");
    });
    expect(value(RULES)).toBe("b.test:8080");
});

test("the user can discard changes during a save", async () => {
    show({proxy_mode: "manual", proxy_rules: "a.test:8080"});
    save_later();
    type_into(RULES, "b.test:8080");
    save();
    button("Discard").click();
    expect(value(RULES)).toBe("a.test:8080");

    await vi.mocked(commands.change_settings).mock.results[0]!.value;
    show({proxy_mode: "manual", proxy_rules: "b.test:8080"});

    expect(value(RULES)).toBe("b.test:8080");
});

test("Enter in a field saves, if there is something to save", () => {
    show({proxy_mode: "manual", proxy_rules: "a.test:8080"});
    document.querySelector<HTMLElement>(RULES)!.focus();
    press("Enter");
    save();
    expect(commands.change_settings).not.toHaveBeenCalled();

    type_into(RULES, "b.test:8080");
    press("Enter");

    expect(commands.change_settings).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({proxy_rules: "b.test:8080"}),
    );
});

test("there has to be a server", () => {
    choose("manual");
    type_into(BYPASS, "a.test");
    save();

    expect(text(`${RULES}-error`)).toBe("Enter a PAC script or proxy rules.");
    expect(document.activeElement).toBe(document.querySelector(RULES));
    expect(commands.change_settings).not.toHaveBeenCalled();
});

test.each([
    ["macos", "Enter a proxy server."],
    ["linux", "Enter proxy rules."],
] as const)("on %s, nobody is asked for a PAC script", (system, error) => {
    vi.mocked(get_platform).mockReturnValue(system);
    show({proxy_mode: "manual", proxy_rules: "proxy.test:8080"});
    type_into(RULES, "");
    save();

    expect(text(`${RULES}-error`)).toBe(error);
});

test("a value that the app refuses gets an error, until the user types", async () => {
    vi.mocked(commands.change_settings).mockRejectedValue({invalid_setting: "proxy_rules"});
    choose("manual");
    type_into(RULES, "a b");
    save();

    await vi.waitFor(() => {
        expect(text(`${RULES}-error`)).toContain("Enter the address of a server");
    });
    expect(value(RULES)).toBe("a b");

    type_into(RULES, "a");
    expect(document.querySelector(`${RULES}-error`)).toBeNull();
});

test("what the user typed stays if it can't be saved", async () => {
    vi.mocked(commands.change_settings).mockRejectedValue({not_saved: "failed"});
    choose("manual");
    type_into(RULES, "a.test:8080");
    save();

    await vi.waitFor(() => {
        save();
        expect(commands.change_settings).toHaveBeenCalledTimes(2);
    });
    expect(document.querySelector<HTMLInputElement>(RULES)!.value).toBe("a.test:8080");
    expect(is_turned_off("Save changes")).toBe(false);
});

test("changes can be discarded", () => {
    show({proxy_mode: "manual", proxy_rules: "a.test:8080"});
    expect(is_turned_off("Save changes")).toBe(true);

    type_into(RULES, "b.test:8080");
    expect(is_turned_off("Save changes")).toBe(false);
    button("Discard").click();

    expect(value(RULES)).toBe("a.test:8080");
    expect(is_turned_off("Save changes")).toBe(true);
    // The button is gone.
    expect(document.activeElement).toBe(mode_select());
});

test("a PAC script turns the other fields off", () => {
    show({proxy_mode: "manual", proxy_rules: "a.test:8080"});
    type_into(PAC_URL, "https://a.test/proxy.pac");

    expect(document.querySelector<HTMLInputElement>(RULES)!.disabled).toBe(true);
    expect(document.querySelector<HTMLInputElement>(BYPASS)!.disabled).toBe(true);
    expect(document.querySelectorAll("main .setting.is-off")).toHaveLength(2);
    expect(text(`${RULES}-hint`)).toBe("Not used with a PAC script.");
    expect(document.querySelector(RULES)!.getAttribute("aria-describedby")).toBe(
        "setting-proxy_rules-hint",
    );
});

test("saving a server removes a PAC script that the system can't use", () => {
    vi.mocked(get_platform).mockReturnValue("macos");
    show(
        {
            proxy_mode: "manual",
            proxy_pac_url: "https://a.test/proxy.pac",
            proxy_rules: "a.test:8080",
        },
        {proxy_problem: "pac_unsupported"},
    );
    save();

    expect(commands.change_settings).toHaveBeenCalledExactlyOnceWith({
        proxy_mode: "manual",
        proxy_pac_url: null,
        proxy_rules: "a.test:8080",
        proxy_bypass: "",
    });
});

test("a button restarts the app for a new proxy", () => {
    show({}, {needs_restart: true});
    button("Restart Zulip").click();

    expect(commands.restart).toHaveBeenCalledOnce();
});

test("an administrator can lock the proxy", () => {
    show({proxy_mode: "manual", proxy_rules: "a.test:8080"}, {}, PROXY_SETTINGS);

    expect(mode_select().disabled).toBe(true);
    expect(document.querySelector<HTMLInputElement>(RULES)!.disabled).toBe(true);
    expect(text("#setting-proxy_mode-lock")).toBe("Set by your administrator");
    expect(document.querySelector(RULES)!.getAttribute("aria-describedby")).toBe(
        "setting-proxy_mode-lock",
    );
    expect(document.querySelector(".actions")).toBeNull();
});

test("an administrator can leave the address to the user", async () => {
    show({proxy_mode: "manual"}, {}, ["proxy_mode", "proxy_bypass"]);
    expect(mode_select().disabled).toBe(true);
    expect(document.querySelector<HTMLInputElement>(BYPASS)!.disabled).toBe(true);
    expect(text("#setting-proxy_mode-error")).toBe(
        "Zulip connects without a proxy until you enter an address.",
    );

    type_into(RULES, "a.test:8080");
    save();
    expect(commands.change_settings).toHaveBeenLastCalledWith({
        proxy_pac_url: null,
        proxy_rules: "a.test:8080",
    });

    // Without an address, the app uses no proxy, so this is not a mistake.
    await vi.mocked(commands.change_settings).mock.results[0]!.value;
    show({proxy_mode: "manual", proxy_rules: "a.test:8080"}, {}, ["proxy_mode"]);
    expect(document.querySelector("#setting-proxy_mode-error")).toBeNull();
    type_into(RULES, "");
    save();
    expect(commands.change_settings).toHaveBeenLastCalledWith({
        proxy_pac_url: null,
        proxy_rules: null,
        proxy_bypass: "",
    });
});

test("on macOS, no address means the proxy of the computer", () => {
    vi.mocked(get_platform).mockReturnValue("macos");
    show({proxy_mode: "manual"}, {}, ["proxy_mode"]);

    expect(field_ids()).toEqual([RULES]);
    expect(text("#setting-proxy_mode-error")).toBe(
        "Zulip uses this computer's proxy settings until you enter an address.",
    );
});

test.each([
    ["no_usable_server", "Zulip can't use this proxy server"],
    ["pac_unsupported", "Zulip can't use a PAC script of its own on this system"],
    ["direct_unsupported", "Zulip can't go around the system's proxy on macOS"],
] as const)("only a user who can change the proxy is asked to: %s", (proxy_problem, reason) => {
    show({proxy_mode: "manual"}, {proxy_problem}, PROXY_SETTINGS);
    expect(text("#setting-proxy_mode-error")).toBe(`${reason}, so your organizations won't load.`);

    show({proxy_mode: "manual"}, {proxy_problem});
    expect(text("#setting-proxy_mode-error")).toMatch(
        new RegExp(`^${reason}\\. Your organizations won't load until you `),
    );
});

test("an administrator can choose only the PAC script", () => {
    show({proxy_mode: "manual"}, {}, ["proxy_mode", "proxy_pac_url"]);

    expect(document.querySelector<HTMLInputElement>(PAC_URL)!.disabled).toBe(true);
    expect(document.querySelector<HTMLInputElement>(RULES)!.disabled).toBe(false);
});

test("the user can save a PAC script", () => {
    choose("manual");
    type_into(PAC_URL, " https://a.test/proxy.pac ");
    save();

    expect(commands.change_settings).toHaveBeenCalledExactlyOnceWith({
        proxy_mode: "manual",
        proxy_pac_url: "https://a.test/proxy.pac",
        proxy_rules: null,
        proxy_bypass: "",
    });
});

test("a field without an error or a hint has no description", () => {
    show({proxy_mode: "manual"});

    const field = document.querySelector(RULES)!;
    expect(field.getAttribute("aria-invalid")).toBeNull();
    expect(field.getAttribute("aria-describedby")).toBeNull();
});

test("there is nothing to discard after the user typed the saved value again", () => {
    show({proxy_mode: "manual", proxy_rules: "a.test:8080"});
    type_into(RULES, "a.test:80");
    expect(button("Discard")).toBeDefined();
    type_into(RULES, "a.test:8080");

    expect(() => button("Discard")).toThrow();
});

test("another mode discards what the user typed", () => {
    show({proxy_mode: "manual", proxy_rules: "a.test:8080"});
    type_into(RULES, "b.test:8080");
    choose("manual");

    expect(value(RULES)).toBe("a.test:8080");
});

test("the problem with the old proxy is gone while the user sets up a new one", () => {
    show({proxy_mode: "direct"}, {proxy_problem: "direct_unsupported"});
    choose("manual");

    expect(document.querySelector("#setting-proxy_mode-error")).toBeNull();
});

test("a search finds all of the fields with their buttons", () => {
    show({proxy_mode: "manual"});
    type_into(".settings-search input", "proxy rules");

    expect(field_ids()).toEqual([PAC_URL, RULES, BYPASS]);
    expect(button("Save changes")).toBeDefined();

    // This leads to the mode that has the fields.
    show({proxy_mode: "system"});
    expect(mode_select()).not.toBeNull();
});

test.each([
    [
        "a look at another section",
        () => {
            button("General").click();
            button("Network").click();
        },
    ],
    [
        "the settings were closed",
        () => {
            shell.show(example_snapshot());
            show({});
        },
    ],
])("what the user didn't save is gone after %s", (_, leave) => {
    choose("manual");
    type_into(RULES, "a.test:8080");

    leave();

    expect(mode_select().value).toBe("system");
    expect(field_ids()).toEqual([]);
});

test("the user learns which addresses the proxy is not for", () => {
    show(
        {proxy_mode: "manual", proxy_rules: "http=a.test:1"},
        {proxy_problem: "https_skips_server"},
    );
    expect(text("#setting-proxy_mode-error")).toBe(
        "These rules have no proxy server for https addresses. Zulip connects to those without a proxy.",
    );

    show(
        {proxy_mode: "manual", proxy_rules: "https=a.test:1"},
        {proxy_problem: "http_skips_server"},
    );
    expect(text("#setting-proxy_mode-error")).toContain("no proxy server for http addresses");

    show({proxy_mode: "manual", proxy_rules: "http=a.test:1"}, {proxy_problem: "no_https_server"});
    expect(text("#setting-proxy_mode-error")).toContain("Zulip can't connect to those.");
});
