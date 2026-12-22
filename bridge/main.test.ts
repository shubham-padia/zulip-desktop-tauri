import {afterEach, beforeEach, expect, test, vi} from "vitest";

vi.mock("./commands.ts");
vi.mock("./history.ts");

const origin = "https://zulip.example.com";

beforeEach(() => {
    vi.resetModules();
    vi.stubGlobal("page_origin", origin);
});

afterEach(() => {
    vi.unstubAllGlobals();
});

// Runs the script in a new page, and returns the page's window.
async function open_page(page: {origin: string; is_frame: boolean}): Promise<object> {
    const page_window = {location: {origin: page.origin}, top: {}};
    if (!page.is_frame) {
        page_window.top = page_window;
    }
    vi.stubGlobal("window", page_window);
    await import("./main.ts");
    return page_window;
}

test("the page of the organization gets the bridge", async () => {
    expect(await open_page({origin, is_frame: false})).toHaveProperty("electron_bridge");
});

test("another site gets nothing", async () => {
    const page = await open_page({origin: "https://login.example.org", is_frame: false});

    expect(page).not.toHaveProperty("electron_bridge");
});

test("a frame gets nothing", async () => {
    expect(await open_page({origin, is_frame: true})).not.toHaveProperty("electron_bridge");
});
