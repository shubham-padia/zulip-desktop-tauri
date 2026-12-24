// @vitest-environment jsdom
import {beforeAll, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import {$t, get_language_display_name} from "./i18n.ts";
import {button, plain, start_shell, text} from "./test_shell.ts";

vi.mock("./commands.ts");

const START_OF_NAME = "\u{2068}";
const END_OF_NAME = "\u{2069}";

let shell: Awaited<ReturnType<typeof start_shell>>;

beforeAll(async () => {
    shell = await start_shell();
});

function show(language: string | null): void {
    const snapshot = example_snapshot();
    snapshot.settings.settings.language = language;
    shell.show(snapshot);
}

test("a name in a sentence can't change the order of the words around it", () => {
    const message = $t({defaultMessage: "{name}, {count, number} unread"}, {name: "a", count: 3});

    expect(message).toBe(`${START_OF_NAME}a${END_OF_NAME}, 3 unread`);
});

test("the app shows another language at once", async () => {
    show(null);
    expect(document.documentElement.lang).toBe("en");
    expect(button("Connect")).toBeDefined();

    vi.mocked(commands.get_translation).mockResolvedValue({
        locale: "de",
        messages: {
            Connect: "Verbinden",
            Organizations: "Organisationen",
            "<z-accounts-link>Find your accounts by email</z-accounts-link> or <z-new-organization-link>create an organization</z-new-organization-link>":
                "<z-new-organization-link>Neue Organisation</z-new-organization-link> oder <z-accounts-link>Konten finden</z-accounts-link>",
        },
    });
    show("de");

    await vi.waitFor(() => {
        expect(document.documentElement.lang).toBe("de");
    });
    expect(button("Verbinden")).toBeDefined();
    expect(document.querySelector(".rail")!.ariaLabel).toBe("Organisationen");
    expect(text(".links")).toBe("Neue Organisation oder Konten finden");
    // Nobody has translated this yet.
    expect(text("h1")).toBe("Welcome to Zulip");
});

test("another change doesn't load the translation again", () => {
    vi.mocked(commands.get_translation).mockClear();
    show("de");

    expect(commands.get_translation).not.toHaveBeenCalled();
});

test("the text stays if the translation can't be loaded", async () => {
    const log_error = vi.spyOn(console, "error").mockReturnValue();
    vi.mocked(commands.get_translation).mockRejectedValue("failed");
    show("fr");

    await vi.waitFor(() => {
        expect(log_error).toHaveBeenCalledOnce();
    });
    expect(button("Verbinden")).toBeDefined();
});

test("the app has another direction for some languages", async () => {
    const a = example_organization("a");
    const snapshot = example_snapshot(a);
    snapshot.settings.settings.language = "he";
    vi.mocked(commands.get_translation).mockResolvedValue({
        locale: "he",
        messages: {},
    });
    vi.mocked(commands.place_page).mockClear();
    shell.show(snapshot);

    await vi.waitFor(() => {
        expect(document.documentElement.dir).toBe("rtl");
    });
    // The rail is on the other side now, so the organization's page moves.
    expect(commands.place_page).toHaveBeenCalledOnce();

    vi.mocked(commands.get_translation).mockResolvedValue({locale: "en", messages: {}});
    show("en");
    await vi.waitFor(() => {
        expect(document.documentElement.dir).toBe("ltr");
    });
});

test("a translation that can't be used stays in English", async () => {
    const log_error = vi.spyOn(console, "error").mockReturnValue();
    vi.mocked(commands.get_translation).mockResolvedValue({
        locale: "sv",
        messages: {"{name}, {count, number} unread": "{name, {count, number} olästa"},
    });
    show("sv");
    await vi.waitFor(() => {
        expect(document.documentElement.lang).toBe("sv");
    });

    const message = $t({defaultMessage: "{name}, {count, number} unread"}, {name: "a", count: 3});
    expect(plain(message)).toBe("a, 3 unread");
    expect(log_error).toHaveBeenCalled();
});

test.each([
    ["be", "Беларуская"],
    ["bqi", "Bakhtiari"],
    ["cy", "Cymraeg"],
    ["eu", "Euskara"],
    ["gl", "Galego"],
    ["mn", "Монгол"],
    ["nn", "Norsk nynorsk"],
    ["si", "සිංහල"],
])("the app knows the name of %s, which some web views lack", (locale, name) => {
    expect(get_language_display_name(locale)).toBe(name);
});

test.each([
    ["en", "English (United States)"],
    ["pt", "Português (Brasil)"],
])("%s has the name of its country, because other countries have one too", (locale, name) => {
    expect(get_language_display_name(locale)).toBe(name);
});
