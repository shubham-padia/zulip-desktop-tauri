// @vitest-environment jsdom
import {afterEach, beforeEach, expect, test, vi} from "vitest";

import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";
import {watch_user} from "./user.ts";

vi.mock("./background.ts", {spy: true});
vi.mock("./commands.ts");

const fetch = vi.fn<typeof globalThis.fetch>();

beforeEach(() => {
    vi.clearAllMocks();
    vi.stubGlobal("fetch", fetch);
});

afterEach(() => {
    vi.unstubAllGlobals();
});

// Loads a page whose server gives this answer, and waits until it has told the
// app.
async function load_page(answer: Response): Promise<void> {
    const listeners = vi.spyOn(window, "addEventListener");
    fetch.mockResolvedValue(answer);
    watch_user();
    expect(fetch).not.toHaveBeenCalled();

    const [, on_load] = listeners.mock.lastCall!;
    window.dispatchEvent(new Event("load"));
    window.removeEventListener("load", on_load);
    expect(fetch).toHaveBeenCalledExactlyOnceWith("/json/users/me");
    const [report] = vi.mocked(log_failure).mock.lastCall!;
    await Promise.allSettled([report]);
}

test("the app hears who is logged in", async () => {
    const answer = {full_name: "Ada", email: "user9@example.com", api_key: "secret"};
    await load_page(Response.json({...answer, delivery_email: "ada@example.com"}));
    expect(commands.report_page_event).toHaveBeenCalledExactlyOnceWith({
        type: "user",
        full_name: "Ada",
        email: "user9@example.com",
        delivery_email: "ada@example.com",
    });
    vi.clearAllMocks();

    await load_page(Response.json(answer));
    expect(commands.report_page_event).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({full_name: "Ada", delivery_email: null}),
    );
});

test.each([
    {
        name: "nobody is logged in",
        answer: Response.json({full_name: "Ada", email: "a"}, {status: 401}),
    },
    {name: "the server answers something else", answer: Response.json(null)},
    {name: "the name has a wrong type", answer: Response.json({full_name: 1, email: "a"})},
])("the app hears nothing if $name", async ({answer}) => {
    await load_page(answer);

    expect(commands.report_page_event).not.toHaveBeenCalled();
});

test("the app hears nothing if the answer isn't JSON", async () => {
    vi.spyOn(console, "warn").mockReturnValue(undefined);
    await load_page(new Response("<p>"));

    expect(commands.report_page_event).not.toHaveBeenCalled();
});
