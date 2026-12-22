// @vitest-environment jsdom
import {beforeAll, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {example_snapshot} from "./example_state.ts";
import {$t} from "./i18n.ts";
import {button, start_shell, text} from "./test_shell.ts";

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
            "<accounts>Find your accounts by email</accounts> or <new>create an organization</new>":
                "<new>Neue Organisation</new> oder <accounts>Konten finden</accounts>",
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
